//! Port of `test/gurka/test_exclude_unpaved_smoothness.cc`.

use std::sync::{Mutex, OnceLock};

use baldr::{K_PEDESTRIAN_ACCESS, Surface};
use graph_reader::GraphReader;
use gurka::assert::raw::expect_path;
use gurka::detail::{get_paths, map_to_coordinates, map_to_coordinates_default};
use gurka::{Map, Nodes, Relations, buildtiles, do_action_waypoints, find_edge, find_node};
use midgard::pointll::PointLL;
use proto::options::Action;

const SUPPORTED_COSTING_MODELS: [&str; 4] = ["auto", "taxi", "bus", "truck"];

/// `SmoothnessNoSurface` and `SmoothnessWithTrackType` share a work dir.
static SMOOTHNESS_NO_SURFACE_DIR: Mutex<()> = Mutex::new(());

fn route(map: &Map, waypoints: &[&str], costing: &str, options: &[(String, String)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        options.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        None,
        None,
        "break",
        None,
    )
}

fn exclude_unpaved(costing: &str, value: &str) -> Vec<(String, String)> {
    vec![(
        format!("/costing_options/{costing}/exclude_unpaved"),
        value.to_owned(),
    )]
}

fn exclude_unpaved_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let grid_size_meters = 100.;

        let ascii_map = r"
   E----F----G----H----I----A----J----K----L
                                 |    |
                                 |    |
                                 |    |
                                 |    |
                                 M----N
    ";

        let ways = gurka::ways! {
            "EF" => {"highway" => "residential", "surface" => "compacted"},
            "FG" => {"highway" => "residential", "surface" => "compacted"},
            "GH" => {"highway" => "residential"},
            "HI" => {"highway" => "residential", "surface" => "unpaved"},
            "IA" => {"highway" => "residential", "surface" => "unpaved"},
            "IJ" => {"highway" => "residential"},
            "JK" => {"highway" => "residential", "surface" => "gravel"},
            "KL" => {"highway" => "residential"},
            "JM" => {"highway" => "residential"},
            "MN" => {"highway" => "residential"},
            "NK" => {"highway" => "residential"},
        };

        let layout = map_to_coordinates_default(ascii_map, grid_size_meters);
        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/exclude_unpaved",
        )
    })
}

/// Routes `from` -> `to` without options, with `exclude_unpaved=0` and with `exclude_unpaved=1`
/// for every supported costing.
fn check_exclude_unpaved(
    from: &str,
    to: &str,
    without: &[&str],
    use_unpaved: &[&str],
    no_unpaved: &[&str],
) {
    let map = exclude_unpaved_map();

    // Without options
    for costing in SUPPORTED_COSTING_MODELS {
        let result = route(map, &[from, to], costing, &[]);
        expect_path(&result, without, "");
    }

    // Use unpaved roads
    for costing in SUPPORTED_COSTING_MODELS {
        let result = route(map, &[from, to], costing, &exclude_unpaved(costing, "0"));
        expect_path(&result, use_unpaved, "");
    }

    // Do not use unpaved roads
    for costing in SUPPORTED_COSTING_MODELS {
        let result = route(map, &[from, to], costing, &exclude_unpaved(costing, "1"));
        expect_path(&result, no_unpaved, "");
    }
}

#[test]
fn exclude_unpaved_test_unpaved_roads_in_the_middle() {
    check_exclude_unpaved(
        "I",
        "L",
        &["IJ", "JK", "KL"],
        &["IJ", "JK", "KL"],
        &["IJ", "JM", "MN", "NK", "KL"],
    );
}

#[test]
fn exclude_unpaved_test_unpaved_roads_unsupported() {
    let map = exclude_unpaved_map();
    let start = "E";
    let end = "L";
    for costing in ["bicycle", "pedestrian"] {
        let result_0 = route(map, &[start, end], costing, &exclude_unpaved(costing, "1"));
        assert_eq!(result_0.trip.as_ref().map_or(0, |t| t.routes.len()), 1);
        let result_1 = route(map, &[start, end], costing, &exclude_unpaved(costing, "0"));
        assert_eq!(result_1.trip.as_ref().map_or(0, |t| t.routes.len()), 1);
        assert_eq!(get_paths(&result_0), get_paths(&result_1));
    }

    // motor_scooter, motorcycle are unsupported costing models too, but the engine does not get
    // routes through unpaved roads. These edges are not allowed in the Allowed and ReverseAllowed
    // methods. It includes only roads that have surface greater than Surface::kDirt(See
    // kMinimumMotorcycleSurface, kMinimumScooterSurface constants).
}

#[test]
fn exclude_unpaved_test_unpaved_roads_in_the_beginning() {
    check_exclude_unpaved(
        "E",
        "H",
        &["EF", "FG", "GH"],
        &["EF", "FG", "GH"],
        &["EF", "FG", "GH"],
    );
}

#[test]
fn exclude_unpaved_test_unpaved_roads_in_the_end() {
    check_exclude_unpaved(
        "G",
        "A",
        &["GH", "HI", "IA"],
        &["GH", "HI", "IA"],
        &["GH", "HI", "IA"],
    );
}

#[test]
fn standalone_smoothness_access() {
    let ascii_map = "\n               \n      A--------B-----1--C-------D\n  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "smoothness" => "impassable"},
        "B1C" => {"highway" => "primary", "smoothness" => "great"},
    };

    let nodes = gurka::nodes! {"1" => {"barrier" => "gate", "smoothness" => "impassable"}};

    let gridsize = 100.0;

    let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(5.107_937_4, 52.088_717_4));

    let mut map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        "test/data/smoothness_access",
    );

    let sqlite = format!(
        "{}test/data/netherlands_admin.sqlite",
        test_utils::source_dir()
    );
    map.config.put("mjolnir.admin", sqlite.as_str()).unwrap();

    let graph_reader =
        test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());

    {
        let (_, edge_1, _, edge_2) = find_edge(&graph_reader, &map.nodes, "AB", "B");
        let (edge_1, edge_2) = (edge_1.unwrap(), edge_2.unwrap());
        // ped only access due to smoothness = impassable.
        // edge_1 = AB
        // edge_2 = BA
        assert_eq!(edge_1.forwardaccess(), u32::from(K_PEDESTRIAN_ACCESS));
        assert_eq!(edge_1.reverseaccess(), u32::from(K_PEDESTRIAN_ACCESS));
        assert_eq!(edge_2.forwardaccess(), u32::from(K_PEDESTRIAN_ACCESS));
        assert_eq!(edge_2.reverseaccess(), u32::from(K_PEDESTRIAN_ACCESS));

        assert_eq!(edge_1.surface(), Surface::Impassable);
        assert_eq!(edge_2.surface(), Surface::Impassable);

        let (_, edge_1, _, edge_2) = find_edge(&graph_reader, &map.nodes, "B1C", "C");
        let (edge_1, edge_2) = (edge_1.unwrap(), edge_2.unwrap());
        // edge_1 = B1C
        // edge_2 = C1B
        // edge is not tossed
        assert_ne!(edge_1.forwardaccess(), 0);
        assert_ne!(edge_1.reverseaccess(), 0);
        assert_ne!(edge_2.forwardaccess(), 0);
        assert_ne!(edge_2.reverseaccess(), 0);

        assert_eq!(edge_1.surface(), Surface::PavedSmooth);
        assert_eq!(edge_2.surface(), Surface::PavedSmooth);

        let node_id = find_node(&graph_reader, &map.nodes, "1");
        let node = graph_reader.nodeinfo(node_id, &mut None).unwrap();
        // ped only access due to smoothness = impassable
        assert_eq!(node.access(), K_PEDESTRIAN_ACCESS);
    }
}

/// The C++ loops iterate a `std::map` built from eight `{"smoothness", ...}` pairs, which keeps
/// only the first of the duplicate keys.
fn smoothness_tags() -> gurka::Tags {
    gurka::tags([
        ("smoothness", "excellent"),
        ("smoothness", "good"),
        ("smoothness", "intermediate"),
        ("smoothness", "bad"),
        ("smoothness", "very_bad"),
        ("smoothness", "horrible"),
        ("smoothness", "very_horrible"),
        ("smoothness", "blah"),
    ])
}

/// Builds `AB` with `tags` plus the smoothness tag and returns its two directed edges' surfaces.
fn build_ab_surfaces(
    ascii_map: &str,
    mut tags: gurka::Tags,
    smoothness_tag: (&String, &String),
    workdir: &str,
) -> (Surface, Surface) {
    tags.entry(smoothness_tag.0.clone())
        .or_insert_with(|| smoothness_tag.1.clone());
    let mut ways = gurka::Ways::new();
    ways.insert("AB".into(), tags);

    let gridsize = 100.0;
    let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(5.107_937_4, 52.088_717_4));
    let map = buildtiles(&layout, &ways, &Nodes::new(), &Relations::new(), workdir);

    let graph_reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();

    let (_, ab_edge, _, ba_edge) = find_edge(&graph_reader, &map.nodes, "AB", "B");
    assert!(ab_edge.is_some());
    assert!(ba_edge.is_some());
    (ab_edge.unwrap().surface(), ba_edge.unwrap().surface())
}

#[test]
fn standalone_smoothness_with_surface() {
    let ascii_map = "\n\t               A----B\n\t  ";

    for smoothness_tag in &smoothness_tags() {
        let tags = gurka::tags! {
            "highway" => "path",
            "foot" => "yes",
            "bicycle" => "yes",
            "horse" => "yes",
            "surface" => "ground",
            "trail_visibility" => "good",
            "width" => "0.5",
        };
        let (ab, ba) = build_ab_surfaces(
            ascii_map,
            tags,
            smoothness_tag,
            "test/data/gurka_smoothness_with_surface",
        );

        // surface always wins
        assert_eq!(ab, Surface::Dirt);
        assert_eq!(ba, Surface::Dirt);
    }
}

#[test]
fn standalone_smoothness_no_surface() {
    let _dir = SMOOTHNESS_NO_SURFACE_DIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let ascii_map = "\n\t               A----B\n\t  ";

    for smoothness_tag in &smoothness_tags() {
        let tags = gurka::tags! {
            "highway" => "path",
            "foot" => "yes",
            "bicycle" => "yes",
            "horse" => "yes",
            "trail_visibility" => "good",
            "width" => "0.5",
        };
        let (ab, ba) = build_ab_surfaces(
            ascii_map,
            tags,
            smoothness_tag,
            "test/data/gurka_smoothness_no_surface",
        );

        #[allow(clippy::match_same_arms)]
        let expected = match smoothness_tag.1.as_str() {
            "excellent" | "good" => Surface::PavedSmooth,
            "intermediate" => Surface::PavedRough,
            "bad" => Surface::Compacted,
            "very_bad" => Surface::Dirt,
            "horrible" => Surface::Gravel,
            "very_horrible" => Surface::Path,
            // fallback to defaults
            _ => Surface::Compacted,
        };
        assert_eq!(ab, expected);
        assert_eq!(ba, expected);
    }
}

#[test]
fn standalone_smoothness_with_track_type() {
    let _dir = SMOOTHNESS_NO_SURFACE_DIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let ascii_map = "\n  \t               A----B\n  \t  ";

    for smoothness_tag in &smoothness_tags() {
        let tags = gurka::tags! {
            "highway" => "track",
            "tracktype" => "grade1",
            "foot" => "yes",
            "bicycle" => "yes",
            "horse" => "yes",
            "trail_visibility" => "good",
            "width" => "0.5",
        };
        let (ab, ba) = build_ab_surfaces(
            ascii_map,
            tags,
            smoothness_tag,
            "test/data/gurka_smoothness_no_surface",
        );

        // tracktype always wins
        assert_eq!(ab, Surface::PavedRough);
        assert_eq!(ba, Surface::PavedRough);
    }
}
