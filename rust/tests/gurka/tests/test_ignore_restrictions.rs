//! Port of `test/gurka/test_ignore_restrictions.cc`.

use std::sync::{Mutex, MutexGuard, OnceLock};

use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::test_utils::resolve;
use gurka::{
    Map, NodeLayout, Nodes, Relation, RelationMember, Relations, Ways, assert, buildtiles_with,
    do_action_matrix, do_action_waypoints, node_member, way_member,
};
use proto::options::Action;

static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

type Opts = Vec<(String, String)>;

fn opts<const N: usize>(kvs: [(String, &str); N]) -> Opts {
    kvs.into_iter().map(|(k, v)| (k, v.to_owned())).collect()
}

fn get_access_mode(costing_mode: &str) -> &'static str {
    match costing_mode {
        "auto" => "motorcar",
        "truck" => "hgv",
        "motorcycle" => "motorcycle",
        "taxi" => "taxi",
        "bus" => "bus",
        "motor_scooter" => "moped",
        "bicycle" => "bicycle",
        _ => panic!("unexpected costing mode {costing_mode}."),
    }
}

fn build(layout: &NodeLayout, ways: &Ways, relations: &Relations, workdir: &str) -> Map {
    let tz = resolve("test/data/tz.sqlite");
    buildtiles_with(
        layout,
        ways,
        &Nodes::new(),
        relations,
        &resolve(workdir),
        [("mjolnir.timezone", tz.as_str())],
    )
}

fn build_second_pass(layout: &NodeLayout, ways: &Ways, workdir: &str) -> Map {
    let tz = resolve("test/data/tz.sqlite");
    buildtiles_with(
        layout,
        ways,
        &Nodes::new(),
        &Relations::new(),
        &resolve(workdir),
        [
            ("mjolnir.timezone", tz.as_str()),
            ("thor.costmatrix.allow_second_pass", "1"),
        ],
    )
}

fn route<S: AsRef<str>>(map: &Map, waypoints: &[S], costing: &str, options: Opts) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        options,
        None,
        None,
        "break",
        None,
    )
}

/// `gurka::do_action` for a route that may throw.
fn try_route(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: Opts,
) -> Result<proto::Api, valhalla::actor::Error> {
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, waypoints)],
        costing,
        options,
        "break",
    );
    let reader =
        gurka::test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = proto::Api::default();
    actor.route(&request, None, Some(&mut api))?;
    Ok(api)
}

fn expect_error_code(result: Result<proto::Api, valhalla::actor::Error>, code: u32, what: &str) {
    match result {
        Ok(_) => panic!("Expected valhalla_exception_t. {what}"),
        Err(valhalla::actor::Error::Valhalla(err)) => assert_eq!(err.code, code, "{what}"),
        Err(e) => panic!("Expected valhalla_exception_t, got {e}. {what}"),
    }
}

fn common_layout() -> &'static NodeLayout {
    static LAYOUT: OnceLock<NodeLayout> = OnceLock::new();
    LAYOUT.get_or_init(|| {
        let gridsize = 500.0;
        let map = r"
      A----------B-----C----D
      |
      E
      |
      |
      F
    ";
        map_to_coordinates_default(map, gridsize)
    })
}

const COMMON_COSTINGS: [&str; 7] = [
    "auto",
    "truck",
    "motorcycle",
    "taxi",
    "bus",
    "bicycle",
    "motor_scooter",
];

fn ignore_common_restrictions(costing: &str) {
    let layout = common_layout();
    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary"},
        "BC" => {"highway" => "secondary"},
        "CD" => {"highway" => "secondary"},
        "AE" => {"highway" => "secondary"},
        "EF" => {"highway" => "secondary",
                 format!("{}:conditional", get_access_mode(costing)) => "no @ (09:00-18:00)"},
    };
    let relations = vec![Relation {
        members: vec![
            RelationMember::new(way_member, "AB", "from"),
            RelationMember::new(way_member, "BC", "to"),
            RelationMember::new(node_member, "B", "via"),
        ],
        tags: gurka::tags! {"type" => "restriction", "restriction" => "no_straight_on"},
    }];
    let map = build(
        layout,
        &ways,
        &relations,
        "test/data/ignore_non_vehicular_restrictions",
    );
    let ignore = format!("/costing_options/{costing}/ignore_non_vehicular_restrictions");

    // first, route through turn restriction, should fail...
    expect_error_code(
        try_route(&map, &["A", "D"], costing, Opts::new()),
        442,
        costing,
    );

    // ...but succeed with ignore_non_vehicular_restrictions
    let r = route(&map, &["A", "D"], costing, opts([(ignore.clone(), "1")]));
    assert::raw::expect_path(&r, &["AB", "BC", "CD"], costing);

    // second, route through time based access restrictions, should fail...
    expect_error_code(
        try_route(
            &map,
            &["A", "F"],
            costing,
            opts([
                ("/date_time/type".to_owned(), "1"),
                ("/date_time/value".to_owned(), "2020-10-10T13:00"),
            ]),
        ),
        442,
        costing,
    );

    //...but succeed with ignore_non_vehicular_restrictions
    let route_succeed = route(
        &map,
        &["A", "F"],
        costing,
        opts([
            (ignore, "1"),
            ("/date_time/type".to_owned(), "1"),
            ("/date_time/value".to_owned(), "2020-10-10T13:00"),
        ]),
    );
    assert::raw::expect_path(&route_succeed, &["AE", "EF"], costing);
}

#[test]
fn common_restriction_test_ignore_common_restrictions() {
    let _guard = lock();
    for costing in COMMON_COSTINGS {
        ignore_common_restrictions(costing);
    }
}

// check that dimensional restrictions are not affected
fn ignore_common_restrictions_fail(costing: &str) {
    if costing == "motorcycle" || costing == "bicycle" || costing == "motor_scooter" {
        return; // no height restrictions for these
    }

    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary"}, "BC" => {"highway" => "secondary", "maxheight" => "2.5"},
        "CD" => {"highway" => "secondary"}, "AE" => {"highway" => "secondary"},
        "EF" => {"highway" => "secondary"},
    };
    let map = build(
        common_layout(),
        &ways,
        &Relations::new(),
        "test/data/ignore_non_vehicular_restrictions",
    );
    let height = format!("/costing_options/{costing}/height");
    let ignore = format!("/costing_options/{costing}/ignore_non_vehicular_restrictions");

    // should fail, too low
    expect_error_code(
        try_route(&map, &["A", "D"], costing, opts([(height.clone(), "3")])),
        442,
        costing,
    );

    // still too low
    expect_error_code(
        try_route(
            &map,
            &["A", "D"],
            costing,
            opts([(ignore, "1"), (height, "3")]),
        ),
        442,
        costing,
    );
}

#[test]
fn common_restriction_test_ignore_common_restrictions_fail() {
    let _guard = lock();
    for costing in COMMON_COSTINGS {
        ignore_common_restrictions_fail(costing);
    }
}

// make sure truck weight restrictions are not affected by the request parameter
#[test]
fn common_restrictions_fail_truck() {
    let gridsize = 500.0;
    let ascii_map = r"
      A----------B-----C----D
    ";
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential", "maxheight" => "2.5"},
        "CD" => {"highway" => "residential"},
    };
    let map = build(
        &layout,
        &ways,
        &Relations::new(),
        "test/data/ignore_non_vehicular_restrictions_truck",
    );

    // too long
    expect_error_code(
        try_route(
            &map,
            &["A", "D"],
            "truck",
            opts([("/costing_options/truck/height".to_owned(), "3")]),
        ),
        442,
        "",
    );

    // ...still too long
    expect_error_code(
        try_route(
            &map,
            &["A", "D"],
            "truck",
            opts([
                (
                    "/costing_options/truck/ignore_non_vehicular_restrictions".to_owned(),
                    "1",
                ),
                ("/costing_options/truck/height".to_owned(), "3"),
            ]),
        ),
        442,
        "",
    );
}

#[derive(Debug, Clone)]
struct Params {
    tag: String,
    value: String,
    conditional_value: String,
    costing: String,
    costing_key: String,
    costing_value: String,
    simple: bool,
    reverse: bool,
}

impl Params {
    #[allow(clippy::too_many_arguments)]
    fn new(
        tag: &str,
        value: &str,
        conditional_value: &str,
        costing: &str,
        costing_key: &str,
        costing_value: &str,
        simple: bool,
        reverse: bool,
    ) -> Self {
        Self {
            tag: tag.to_owned(),
            value: value.to_owned(),
            conditional_value: conditional_value.to_owned(),
            costing: costing.to_owned(),
            costing_key: costing_key.to_owned(),
            costing_value: costing_value.to_owned(),
            simple,
            reverse,
        }
    }

    fn costing_option(&self) -> Opts {
        vec![(
            format!("/costing_options/{}/{}", self.costing, self.costing_key),
            self.costing_value.clone(),
        )]
    }
}

fn truck_key(truck_opt: &str) -> &str {
    if truck_opt == "axles" {
        "axle_count"
    } else {
        truck_opt
    }
}

fn destination_access_restriction_simple_params() -> Vec<Params> {
    let mut res = Vec::new();
    let conditional_values = [
        "none @ destination",
        "none @ (destination)",
        "none @ delivery",
        "no @ destination",
    ];

    for auto_opts in ["height", "width"] {
        for cv in conditional_values {
            let tag = format!("max{auto_opts}");
            res.push(Params::new(
                &tag, "3", cv, "auto", auto_opts, "5", false, false,
            ));
            res.push(Params::new(
                &format!("{tag}:forward"),
                "3",
                cv,
                "auto",
                auto_opts,
                "5",
                false,
                false,
            ));
            res.push(Params::new(
                &format!("{tag}:backward"),
                "3",
                cv,
                "auto",
                auto_opts,
                "5",
                false,
                true,
            ));
        }
    }

    for truck_opts in ["height", "length", "width", "weight", "axles"] {
        for cv in conditional_values {
            let tag = format!("max{truck_opts}");
            let key = truck_key(truck_opts);
            res.push(Params::new(&tag, "3", cv, "truck", key, "5", false, false));
            if truck_opts != "axles" {
                res.push(Params::new(
                    &format!("{tag}:forward"),
                    "3",
                    cv,
                    "truck",
                    key,
                    "5",
                    false,
                    false,
                ));
                res.push(Params::new(
                    &format!("{tag}:backward"),
                    "3",
                    cv,
                    "truck",
                    key,
                    "5",
                    false,
                    true,
                ));
            }
        }
    }

    // don't forget hazmat
    res.push(Params::new(
        "hazmat",
        "no",
        "none @ destination",
        "truck",
        "hazmat",
        "1",
        false,
        false,
    ));
    res
}

fn destination_access_restriction_simple(p: &Params) {
    let ascii_map = r"
      A----B-----C----D
    ";
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {
            "highway" => "residential",
            p.tag.clone() => p.value.clone(),
            format!("{}:conditional", p.tag) => p.conditional_value.clone(),
        },
        "CD" => {"highway" => "residential"},
    };
    let map = build_second_pass(
        &layout,
        &ways,
        "test/data/destination_access_restrictions_simple",
    );

    // should succeed
    let waypoints = if p.reverse { ["D", "A"] } else { ["A", "D"] };
    route(&map, &waypoints, &p.costing, p.costing_option());

    // better yet, call costmatrix which gives us a warning on second pass
    let mut options = p.costing_option();
    options.push(("/prioritize_bidirectional".to_owned(), "1".to_owned()));
    let result = do_action_matrix(
        Action::SourcesToTargets,
        &map,
        &[waypoints[0]],
        &[waypoints[1]],
        &p.costing,
        options,
        None,
        None,
        None,
    );
    let warnings = result.info.as_ref().map_or(&[][..], |i| &i.warnings[..]);
    assert!(!warnings.is_empty(), "{p:?}");
    assert_eq!(warnings[0].code, 400, "{p:?}");
}

#[test]
fn destination_access_restriction_test_simple_destination_access_restriction_simple() {
    for p in destination_access_restriction_simple_params() {
        destination_access_restriction_simple(&p);
    }
}

fn destination_access_restriction_with_mask_params() -> Vec<Params> {
    let mut res = Vec::new();
    for simple in [true, false] {
        for auto_opts in ["height", "width"] {
            let tag = format!("max{auto_opts}");
            res.push(Params::new(
                &tag,
                "3",
                "none @ destination",
                "auto",
                auto_opts,
                "5",
                simple,
                false,
            ));
            res.push(Params::new(
                &format!("{tag}:forward"),
                "3",
                "none @ destination",
                "auto",
                auto_opts,
                "5",
                simple,
                false,
            ));
        }

        for truck_opts in ["height", "length", "width", "weight", "axles"] {
            let tag = format!("max{truck_opts}");
            let key = truck_key(truck_opts);
            res.push(Params::new(
                &tag,
                "3",
                "none @ destination",
                "truck",
                key,
                "5",
                simple,
                false,
            ));
            if truck_opts != "axles" {
                res.push(Params::new(
                    &format!("{tag}:forward"),
                    "3",
                    "none @ destination",
                    "truck",
                    key,
                    "5",
                    simple,
                    false,
                ));
                res.push(Params::new(
                    &format!("{tag}:backward"),
                    "3",
                    "none @ destination",
                    "truck",
                    key,
                    "5",
                    simple,
                    true,
                ));
            }
        }
        // don't forget hazmat
        res.push(Params::new(
            "hazmat",
            "no",
            "none @ destination",
            "truck",
            "hazmat",
            "1",
            simple,
            false,
        ));
        res.push(Params::new(
            "hazmat:forward",
            "no",
            "none @ destination",
            "truck",
            "hazmat",
            "1",
            simple,
            false,
        ));
        res.push(Params::new(
            "hazmat:backward",
            "no",
            "none @ destination",
            "truck",
            "hazmat",
            "1",
            simple,
            true,
        ));
    }
    res
}

fn destination_access_restriction_with_mask(p: &Params) {
    let ascii_map = r"
      A----B-----C----D------E------F
           |          |
           |          |
           |          |
           |          |
           G----------H
    ";
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let mut ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {
            "highway" => "residential",
            p.tag.clone() => p.value.clone(),
            format!("{}:conditional", p.tag) => p.conditional_value.clone(),
        },
        "BG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"},
        "HD" => {"highway" => "residential"},
        "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
    };

    // test a "simple" scenario with just BC having the excepted restriction
    if p.simple {
        ways.insert("CD".to_owned(), gurka::tags! {"highway" => "residential"});
    } else {
        // ..and one where both BC and CD have it
        ways.insert(
            "CD".to_owned(),
            gurka::tags! {
                "highway" => "residential",
                p.tag.clone() => p.value.clone(),
                format!("{}:conditional", p.tag) => p.conditional_value.clone(),
            },
        );
    }

    let (waypoints_base, waypoints, expected_path_base, expected_path): (
        [&str; 2],
        [&str; 2],
        &[&str],
        &[&str],
    ) = if p.reverse {
        (
            ["F", "A"],
            ["F", "B"],
            &["EF", "DE", "HD", "GH", "BG", "AB"],
            &["EF", "DE", "CD", "BC"],
        )
    } else {
        (
            ["A", "F"],
            ["B", "F"],
            &["AB", "BG", "GH", "HD", "DE", "EF"],
            &["BC", "CD", "DE", "EF"],
        )
    };

    // tag can contain a colon (e.g. maxheight:forward) which is illegal in windows paths
    let tag_dir = p.tag.replace(':', "_");
    let map = build_second_pass(
        &layout,
        &ways,
        &format!(
            "test/data/destination_access_restrictions_{}_{}_{}",
            p.costing,
            tag_dir,
            if p.simple { "simple" } else { "not_simple" }
        ),
    );

    // base case: we don't start on a restricted edge, BC and DE are not allowed
    let r = route(&map, &waypoints_base, &p.costing, p.costing_option());
    assert::raw::expect_path(&r, expected_path_base, &format!("{p:?}"));

    // start on a restricted edge, shouldn't take the detour
    let r = route(&map, &waypoints, &p.costing, p.costing_option());
    assert::raw::expect_path(
        &r,
        expected_path,
        &format!(
            "Failed with tag {}{}",
            p.tag,
            if p.simple { ", simple" } else { ", not simple" }
        ),
    );
}

#[test]
fn destination_access_restriction_test_destination_access_restriction_with_mask() {
    for p in destination_access_restriction_with_mask_params() {
        destination_access_restriction_with_mask(&p);
    }
}

#[test]
fn stand_alone_multiple_destination_access_restrictions() {
    let ascii_map = r"
      A----B-----C----D------E------F
           |                 |
           |                 |
           |                 |
           |                 |
           G-----------------H
    ";
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {
            "highway" => "residential",
            "maxheight" => "2",
            "maxheight:conditional" => "no @ destination",
            "maxweight" => "2",
            "maxweight:conditional" => "no @ destination",
            "maxwidth" => "2",
            "maxwidth:conditional" => "no @ destination",
        },
        "CD" => {
            "highway" => "residential",
            "maxheight" => "2",
            "maxheight:conditional" => "no @ destination",
            "maxweight" => "2",
            "maxweight:conditional" => "no @ destination",
        },
        "DE" => {
            "highway" => "residential",
            "maxheight" => "2",
            "maxheight:conditional" => "no @ destination",
        },
        "BG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"},
        "HE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
    };
    let map = build_second_pass(
        &layout,
        &ways,
        "test/data/multiple_dest_access_restrictions",
    );
    let truck_opts = || {
        opts([
            ("/costing_options/truck/height".to_owned(), "4"),
            ("/costing_options/truck/weight".to_owned(), "4"),
            ("/costing_options/truck/width".to_owned(), "4"),
        ])
    };

    // base case takes the long route
    let r = route(&map, &["A", "F"], "truck", truck_opts());
    assert::raw::expect_path(&r, &["AB", "BG", "GH", "HE", "EF"], "");

    // now start at B, should be allowed to use the short route
    let r = route(&map, &["B", "F"], "truck", truck_opts());
    assert::raw::expect_path(&r, &["BC", "CD", "DE", "EF"], "");

    // now test the reverse case: start on an edge with only one restriction
    // shouldn't be able to get onto edges with more than the initial one
    let r = route(&map, &["E", "A"], "truck", truck_opts());
    assert::raw::expect_path(&r, &["HE", "GH", "BG", "AB"], "");
}
