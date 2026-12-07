//! Port of `test/gurka/test_elevation.cc`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::assert_is_empty
)]

use std::collections::{BTreeMap, HashSet};

use baldr::{GraphId, K_NO_ELEVATION_DATA, TileEdge, Use};
use graph_reader::GraphReader;
use gurka::detail::{build_pbf, map_to_coordinates};
use gurka::{
    BuildStage, Map, NodeLayout, Nodes, Relations, buildtiles_with, do_action, do_action_waypoints,
    find_edge_by_nodes,
};
use midgard::aabb2::AABB2;
use midgard::pointll::PointLL;
use proto::options::Action;
use serde_json::Value;

const WORKDIR: &str = "test/data/gurka_elevation";

fn json_escape(unescaped: &str) -> String {
    let quoted = serde_json::to_string(unescaped).unwrap();
    quoted[1..quoted.len() - 1].to_owned()
}

fn expect_near(actual: f64, expected: f64, margin: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= margin,
        "{what}: {actual} is not within {margin} of {expected}"
    );
}

fn as_f32(v: &Value) -> f32 {
    v.as_f64().unwrap() as f32
}

fn height_request(shape: &str) -> String {
    format!(
        r#"{{"height_precision":1,"resample_distance":30,"encoded_polyline":"{}"}}"#,
        json_escape(shape)
    )
}

fn height_json(map: &Map, request: &str) -> Value {
    let mut height_json = String::new();
    do_action(Action::Height, map, request, None, Some(&mut height_json));
    serde_json::from_str(&height_json).unwrap()
}

fn action_json(
    action: Action,
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: &[(&str, &str)],
) -> Value {
    let mut json = String::new();
    do_action_waypoints(
        action,
        map,
        waypoints,
        costing,
        options.iter().copied(),
        None,
        Some(&mut json),
        "break",
        None,
    );
    serde_json::from_str(&json).unwrap()
}

fn write_hgt(path: &str, tile: &[i16]) {
    let bytes: Vec<u8> = tile.iter().flat_map(|h| h.to_be_bytes()).collect();
    std::fs::write(path, bytes).expect("File stream is not good");
}

// we need to prove that what we store in the graph is roughly equivalent to pulling it out of the
// elevation tile directly, we dont even care what the values are, just that they are
// approximately similar, the only other thing to do is validate the response format looks
// good but in order to pull the data out to compare you're already doing that
#[test]
fn standalone_elevation_compare_to_skadi() {
    let ascii_map = r"
                 A---B
                 |   |
                 |   C
                 |
              D--E-----F------G
              |        |
              |        |
              |        1
              H--I-----J
                       2
                       |
                       |
             K---L-----M
             |         |
             |         |
             N---O-----P
             |   |     |
             |   |     |
             Q---R-----S

    T--3--U        separate components, far from the cluster and not to scale
    V-4-W-5-X-6-Y                     motorway, contracts to one shortcut
    Z--0=b=8~~9--7                    plain, bridge, tunnel, ferry
  ";
    let _ = ascii_map;

    let ways = gurka::ways! {
        "KNQ" => {"highway" => "service", "service" => "alley"},
        "NOP" => {"highway" => "residential", "name" => "East Chestnut Street"},
        "QRS" => {"highway" => "service", "service" => "alley"},
        "OR" => {"highway" => "service", "service" => "alley"},
        "SPM2J1F" => {"highway" => "service", "service" => "alley"},
        "KLM" => {"highway" => "service", "service" => "alley", "name" => "East Center Alley"},
        "DEFG" => {"highway" => "service", "service" => "alley", "name" => "North Alley"},
        "DH" => {"highway" => "service", "service" => "alley"},
        "HIJ" => {"highway" => "secondary", "name" => "East Main Street"},
        "EABC" => {"highway" => "service", "service" => "driveway"},
        "T3U" => {"highway" => "service"},
        "V4W" => {"highway" => "motorway", "name" => "Ridge Freeway"},
        "W5X" => {"highway" => "motorway", "name" => "Ridge Freeway"},
        "X6Y" => {"highway" => "motorway", "name" => "Ridge Freeway"},
        "Z0" => {"highway" => "secondary", "name" => "Harbour Road"},
        "0b8" => {"highway" => "secondary", "name" => "Harbour Road", "bridge" => "yes"},
        "89" => {"highway" => "secondary", "name" => "Harbour Road", "tunnel" => "yes"},
        "97" => {"route" => "ferry", "motor_vehicle" => "yes", "name" => "The Crossing"},
    };

    // Create our layout based on real world data.
    // Really the only one we care about is SPM2J1F or omsid 326371867
    let mut layout = NodeLayout::new();
    for (name, lng, lat) in [
        ("1", -76.494_582_3, 40.651_747_8),
        ("2", -76.494_532_2, 40.651_637_7),
        ("A", -76.495_162_7, 40.652_699_5),
        ("B", -76.494_847_6, 40.652_754_5),
        ("C", -76.494_814_2, 40.652_615_4),
        ("D", -76.495_655_5, 40.652_148_1),
        ("E", -76.495_125_4, 40.652_162_5),
        ("F", -76.494_635_4, 40.652_188_9),
        ("G", -76.494_053, 40.652_227_6),
        ("H", -76.495_616_5, 40.651_630_4),
        ("I", -76.495_080_3, 40.651_664_7),
        ("J", -76.494_559_7, 40.651_698),
        ("K", -76.495_814_3, 40.651_134_8),
        ("L", -76.495_134_9, 40.650_690_8),
        ("M", -76.494_498_7, 40.651_217_2),
        ("N", -76.495_765_3, 40.650_654_1),
        ("O", -76.495_134_9, 40.650_690_8),
        ("P", -76.494_459_9, 40.650_730_1),
        ("Q", -76.495_723_5, 40.650_243_4),
        ("R", -76.495_086_5, 40.650_191_9),
        ("S", -76.494_406_9, 40.650_291_6),
        ("T", -76.8, 40.2),
        ("3", -76.79, 40.21),
        ("U", -76.78, 40.22),
        // a separate component, clear of the bicycle routes asserted above
        ("V", -76.6500, 40.40),
        ("4", -76.6375, 40.40),
        ("W", -76.6250, 40.40),
        ("5", -76.6125, 40.40),
        ("X", -76.6000, 40.40),
        ("6", -76.5875, 40.40),
        ("Y", -76.5750, 40.40),
        ("Z", -76.70, 40.30),
        ("0", -76.68, 40.30),
        ("b", -76.67, 40.30),
        ("8", -76.66, 40.30),
        ("9", -76.64, 40.30),
        ("7", -76.62, 40.30),
    ] {
        // first insert wins, like std::map::insert
        layout
            .entry(name.to_owned())
            .or_insert_with(|| PointLL::new(lng, lat));
    }

    // create a fake elevation tile over the gurka map area
    let bottom_left = PointLL::new(-77.0, 40.0);
    let upper_right = PointLL::new(-76.0, 41.0);
    let corner_to_corner_dist = bottom_left.distance(&upper_right);
    // just a randomly chosen max height that will create reasonable changes in local elevation
    let max_height = 9000.0;
    let mut tile = vec![0i16; 3601 * 3601];
    for i in 0..3601usize {
        // latitude pixels
        for j in 0..3601usize {
            // longitude pixels
            // we set the height at each pixel of the srtm tile based on its lat lon, scaled by the
            // distance of the pixel from the bottom left corner of the tile
            let lon = (j as f64 / 3601.0) - 77.0;
            let lat = (i as f64 / 3601.0) + 40.0;
            let dist_ratio = bottom_left.distance(&PointLL::new(lon, lat)) / corner_to_corner_dist;
            tile[i * 3601 + j] = (dist_ratio * max_height).round() as i16;
        }
    }

    let workdir = test_utils::resolve(WORKDIR);
    std::fs::create_dir_all(&workdir).unwrap();

    // actually store it
    write_hgt(&format!("{workdir}/N40W077.hgt"), &tile);

    let pbf_filename = format!("{workdir}/map.pbf");
    let (node_osm_ids, way_osm_ids) = build_pbf(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        &pbf_filename,
        true,
    )
    .unwrap();

    let mut config = test_utils::make_config::<&str, &str>(&workdir, [], &HashSet::new());
    config
        .put("mjolnir.tile_dir", &format!("{workdir}/tiles"))
        .unwrap();
    config.put("additional_data.elevation", &workdir).unwrap();
    let map = Map {
        config,
        nodes: layout.clone(),
        node_osm_ids,
        way_osm_ids,
    };

    mjolnir::build_tile_set::build_tile_set(
        &map.config,
        &[pbf_filename],
        BuildStage::Initialize,
        BuildStage::Validate,
    )
    .unwrap();

    for waypoints in [["T", "3", "U"], ["U", "3", "T"]] {
        let trace = format!(
            "{} through {} to {}",
            waypoints[0], waypoints[1], waypoints[2]
        );

        let through_result = action_json(
            Action::Route,
            &map,
            &waypoints,
            "bicycle",
            &[
                ("/locations/0/type", "break"),
                ("/locations/1/type", "through"),
                ("/locations/2/type", "break"),
                ("/elevation_interval", "30"),
            ],
        );
        let through_elevation = through_result
            .pointer("/trip/legs/0/elevation")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("{trace}"));
        let through_shape = through_result
            .pointer("/trip/legs/0/shape")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("{trace}"));

        let height_result = height_json(&map, &height_request(through_shape));
        let height_elevation = height_result
            .pointer("/height")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("{trace}"));

        assert_eq!(through_elevation.len(), height_elevation.len(), "{trace}");

        for (t, h) in through_elevation.iter().zip(height_elevation) {
            expect_near(f64::from(as_f32(t)), f64::from(as_f32(h)), 0.5, &trace);
        }
    }

    // try a bunch of routes
    for waypoints in [["S", "F"], ["C", "N"]] {
        // get a route with elevation included
        let result = action_json(
            Action::Route,
            &map,
            &waypoints,
            "bicycle",
            &[("/elevation_interval", "30")],
        );

        // for each leg
        for leg_index in 0..waypoints.len() - 1 {
            // pull out the shape from the leg
            let s = result
                .pointer(&format!("/trip/legs/{leg_index}/shape"))
                .and_then(Value::as_str)
                .expect("leg shape");

            let height = height_json(&map, &height_request(s));

            // pull out the elevation from the route result leg
            let elevation = result
                .pointer(&format!("/trip/legs/{leg_index}/elevation"))
                .and_then(Value::as_array)
                .expect("leg elevation");
            let mut elevation_along_edges = Vec::new();
            for e in elevation {
                let v = (as_f32(e) * 10.0).round() / 10.0;
                elevation_along_edges.push(v);
                println!("{v}");
            }

            // pull out the elevation from the height result
            let elevation = height
                .pointer("/height")
                .and_then(Value::as_array)
                .expect("height");
            let mut elevation_from_skadi = Vec::new();
            for e in elevation {
                let v = (as_f32(e) * 10.0).round() / 10.0;
                elevation_from_skadi.push(v);
                println!("{v}");
            }

            assert_eq!(elevation_along_edges.len(), elevation_from_skadi.len());
            for (a, b) in elevation_along_edges.iter().zip(&elevation_from_skadi) {
                expect_near(f64::from(*a), f64::from(*b), 0.5, "route vs skadi");
            }
        }
    }

    // a quick test for when you request a route without elevation that its not there
    // get a route without elevation included
    for waypoints in [["S", "F"], ["C", "N"]] {
        let result = action_json(Action::Route, &map, &["S", "F"], "bicycle", &[]);

        for leg_index in 0..waypoints.len() - 1 {
            let elevation = result.pointer(&format!("/trip/legs/{leg_index}/elevation"));
            assert!(!elevation.is_some_and(Value::is_array));
        }
    }

    // shortcuts keep mean elevation and grade, but not the postings
    {
        let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
        let postings = |found: &(GraphId, TileEdge)| {
            let edge = &found.1;
            let tile = reader.get_graph_tile(found.0).unwrap();
            let info = tile.edgeinfo(edge).unwrap();
            let (encoded, _interval) = info.encoded_elevation(edge.length());
            assert_eq!(info.has_elevation(), !encoded.is_empty());
            assert_ne!(info.mean_elevation(), K_NO_ELEVATION_DATA);
            encoded.len()
        };

        let mut shortcuts = 0usize;
        for tile_id in reader.get_tile_set() {
            let tile = reader.get_graph_tile(tile_id).unwrap();
            for edge in tile.directed_edges() {
                if !edge.is_shortcut() {
                    continue;
                }
                shortcuts += 1;
                assert!(
                    !tile.edgeinfo(edge).unwrap().has_elevation(),
                    "shortcut postings duplicate its base edges and are never read"
                );
                assert_ne!(
                    tile.edgeinfo(edge).unwrap().mean_elevation(),
                    K_NO_ELEVATION_DATA
                );
                assert_ne!(edge.weighted_grade(), 0, "costing reads grade on shortcuts");
            }
        }
        assert!(
            shortcuts > 0,
            "no shortcuts were built, so the check above proves nothing"
        );

        // an ordinary edge keeps its postings; anything the runtime can interpolate stores none
        assert!(
            postings(&find_edge_by_nodes(&reader, &layout, "V", "W")) > 0,
            "plain motorway"
        );
        assert!(
            postings(&find_edge_by_nodes(&reader, &layout, "Z", "0")) > 0,
            "plain secondary"
        );

        let bridge = find_edge_by_nodes(&reader, &layout, "0", "8");
        assert!(bridge.1.bridge(), "way is not tagged as a bridge");
        assert_eq!(postings(&bridge), 0, "bridge");

        let tunnel = find_edge_by_nodes(&reader, &layout, "8", "9");
        assert!(tunnel.1.tunnel(), "way is not tagged as a tunnel");
        assert_eq!(postings(&tunnel), 0, "tunnel");

        let ferry = find_edge_by_nodes(&reader, &layout, "9", "7");
        assert_eq!(ferry.1.use_type(), Use::Ferry, "way is not a ferry");
        assert_eq!(postings(&ferry), 0, "ferry");
    }

    let unreachable_ok = [
        ("/elevation_interval", "30"),
        ("/locations/0/minimum_reachability", "0"),
        ("/locations/1/minimum_reachability", "0"),
    ];

    // routing over the contracted chain still returns a profile, because FormPath recovers the
    // shortcut into base edges that do carry postings
    {
        let result = action_json(Action::Route, &map, &["V", "Y"], "auto", &unreachable_ok);
        let elevation = result
            .pointer("/trip/legs/0/elevation")
            .and_then(Value::as_array)
            .expect("elevation");
        let shape = result
            .pointer("/trip/legs/0/shape")
            .and_then(Value::as_str)
            .expect("shape");
        assert!(
            elevation.len() > 150,
            "the whole ~6km chain should be covered at 30m"
        );

        // same skadi comparison the bicycle legs above make, over a path built from a shortcut
        let height_result = height_json(&map, &height_request(shape));
        let heights = height_result
            .pointer("/height")
            .and_then(Value::as_array)
            .expect("heights");
        assert_eq!(elevation.len(), heights.len());
        for (i, (e, h)) in elevation.iter().zip(heights).enumerate() {
            expect_near(
                f64::from(as_f32(e)),
                f64::from(as_f32(h)),
                0.5,
                &format!("posting {i}"),
            );
        }
    }

    // a route across the bridge, tunnel and ferry still gets a complete profile
    {
        let result = action_json(Action::Route, &map, &["Z", "7"], "auto", &unreachable_ok);
        let elevation = result
            .pointer("/trip/legs/0/elevation")
            .and_then(Value::as_array)
            .expect("elevation");
        assert!(
            elevation.len() > 150,
            "the whole ~6km chain should be covered at 30m"
        );
        for e in elevation {
            assert_ne!(as_f32(e), K_NO_ELEVATION_DATA);
        }
    }

    // starting mid-bridge takes SetElevation's trimmed branch, which interpolates the stored
    // array rather than copying it
    {
        let result = action_json(Action::Route, &map, &["b", "7"], "auto", &unreachable_ok);
        let elevation = result
            .pointer("/trip/legs/0/elevation")
            .and_then(Value::as_array)
            .expect("elevation");
        // proves the origin really snapped mid-bridge: node 8 would give 3.4km, node 0 would give
        // 5.1km
        let length = result
            .pointer("/trip/legs/0/summary/length")
            .and_then(Value::as_f64)
            .expect("length");
        expect_near(length, 4.24, 0.15, "origin did not snap mid-edge");
        assert!(
            elevation.len() > 100,
            "~4km from mid-bridge to the far side of the ferry"
        );
        for e in elevation {
            assert_ne!(as_f32(e), K_NO_ELEVATION_DATA);
        }
    }

    // trace_attributes serves the same profile and still reports mean elevation per edge
    {
        let result = action_json(
            Action::TraceAttributes,
            &map,
            &["V", "4", "W", "5", "X", "6", "Y"],
            "auto",
            &[("/elevation_interval", "30")],
        );
        let elevation = result
            .pointer("/elevation")
            .and_then(Value::as_array)
            .expect("elevation");
        assert!(elevation.len() > 150);

        let edges = result
            .pointer("/edges")
            .and_then(Value::as_array)
            .expect("edges");
        assert!(!edges.is_empty());
        for edge in edges {
            assert!(
                edge.get("mean_elevation").is_some(),
                "omitted only when it is kNoElevationData"
            );
        }
    }
}

// E6 Ekebergtunnelen / Svartdalstunnelen (Oslo), 30 m per character: both one-way tubes with all
// their ramps, westbound on top. Portals keep their real heights.
#[test]
fn standalone_oslo_tunnel_junctions() {
    const K_RIDGE: f32 = 250.0;
    let portals: BTreeMap<char, f32> = [
        ('A', 5.0),
        ('B', 2.0),
        ('C', 31.0),
        ('D', 15.0),
        ('P', 21.0),
        ('R', 22.0),
        ('T', 25.0),
        ('S', 34.0),
        ('Q', 42.0),
        ('Y', 120.0),
        ('Z', 118.0),
    ]
    .into_iter()
    .collect();
    let elevation_dir = test_utils::resolve("test/data/gurka_oslo_tunnels_elevation");

    let ascii_map = r"
                                                  r
                                                  R
                                                  |
                                                  |  p
      d-D----H--------1                  2--------O--P        V---S-s
                       \                /                    /
  b-B------F------------J--------------L---------N------W---X----------------------------------Z-z

  a-A------E-----I---------K------------------M--------U---------------------------------------Y-y
                /                              \        \
     c-C----G--3                                4---T    5---Q-q
                                                    t
  ";
    // near the equator a character is 30 m both ways
    let layout = map_to_coordinates(ascii_map, 30.0, PointLL::new(10.75, 0.01));
    let trunk_open = [("highway", "trunk"), ("oneway", "yes")];
    let link_open = [("highway", "trunk_link"), ("oneway", "yes")];
    let trunk_tunnel = [("highway", "trunk"), ("tunnel", "yes"), ("oneway", "yes")];
    let link_tunnel = [
        ("highway", "trunk_link"),
        ("tunnel", "yes"),
        ("oneway", "yes"),
    ];
    let mut ways = gurka::Ways::new();
    for (name, tags) in [
        ("zZ", &trunk_open[..]),
        ("ZXWNLJFB", &trunk_tunnel[..]),
        ("Bb", &trunk_open[..]),
        ("XVS", &link_tunnel[..]),
        ("Ss", &link_open[..]),
        ("rR", &trunk_open[..]),
        ("RO2L", &trunk_tunnel[..]),
        ("pP", &link_open[..]),
        ("PO", &link_tunnel[..]),
        ("J1HD", &link_tunnel[..]),
        ("Dd", &link_open[..]),
        ("aA", &trunk_open[..]),
        ("AEIKMUY", &trunk_tunnel[..]),
        ("Yy", &trunk_open[..]),
        ("cC", &link_open[..]),
        ("CG3I", &link_tunnel[..]),
        ("M4T", &trunk_tunnel[..]),
        ("Tt", &trunk_open[..]),
        ("qQ", &link_open[..]),
        ("Q5U", &link_tunnel[..]),
    ] {
        ways.entry(name.to_owned())
            .or_insert_with(|| gurka::tags(tags.iter().copied()));
    }

    // portal height within 40 m of a portal or its surface road, the ridge from 60 m on
    let mut valley: Vec<(PointLL, f32)> = Vec::new();
    let mut points: Vec<PointLL> = Vec::new();
    for (&portal, &height) in &portals {
        for ch in [portal, portal.to_ascii_lowercase()] {
            valley.push((layout[&ch.to_string()], height));
            points.push(valley.last().unwrap().0);
        }
    }
    let bbox = AABB2::from_pts(&points);
    let mut tile = vec![0i16; 3601 * 3601];
    for row in 0..3601usize {
        for col in 0..3601usize {
            let ll = PointLL::new(10.0 + col as f64 / 3600., 1.0 - row as f64 / 3600.);
            let mut distance = f64::MAX;
            let mut ground = K_RIDGE;
            if ll.lat() > bbox.miny() - 0.01
                && ll.lat() < bbox.maxy() + 0.01
                && ll.lng() > bbox.minx() - 0.01
                && ll.lng() < bbox.maxx() + 0.01
            {
                for (v, height) in &valley {
                    if ll.distance(v) < distance {
                        distance = ll.distance(v);
                        ground = *height;
                    }
                }
            }
            let ridge = ((distance - 40.) / 20.).clamp(0., 1.);
            let height = (f64::from(ground) + f64::from(K_RIDGE - ground) * ridge) as i16;
            tile[row * 3601 + col] = height;
        }
    }
    std::fs::create_dir_all(&elevation_dir).unwrap();
    write_hgt(&format!("{elevation_dir}/N00E010.hgt"), &tile);

    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_oslo_tunnels",
        [("additional_data.elevation", elevation_dir.as_str())],
    );

    let dem = skadi::Sample::new(&elevation_dir);
    let height_at = |node: &str| dem.get(&map.nodes[node]);
    let mut low = K_RIDGE;
    let mut high = 0.0f32;
    for (&portal, &height) in &portals {
        expect_near(
            height_at(&portal.to_string()),
            f64::from(height),
            1.,
            &portal.to_string(),
        );
        low = low.min(height);
        high = high.max(height);
    }
    for ch in "FJLNWXHOVEIKMUG".chars() {
        let h = height_at(&ch.to_string());
        assert!(h > f64::from(high) + 50., "{ch}: {h}");
    }

    // every surface entry to every exit it can reach
    let routes = [
        ("a", "t"),
        ("a", "y"),
        ("c", "t"),
        ("c", "y"),
        ("q", "y"),
        ("z", "s"),
        ("z", "b"),
        ("z", "d"),
        ("r", "b"),
        ("r", "d"),
        ("p", "b"),
        ("p", "d"),
    ];
    for (from, to) in routes {
        let trace = format!("{from} -> {to}");
        let result = do_action_waypoints(
            Action::Route,
            &map,
            &[from, to],
            "auto",
            [("/elevation_interval", "30")],
            None,
            None,
            "break",
            None,
        );
        let mut profile: Vec<f32> = Vec::new();
        for node in &result.trip.as_ref().unwrap().routes[0].legs[0].node {
            if let Some(edge) = &node.edge
                && edge.tunnel
            {
                profile.extend_from_slice(&edge.elevation);
            }
        }
        // portals keep their own height and everything in between blends the portal heights
        assert!(!profile.is_empty(), "{trace}");
        let from_portal = portals[&from.chars().next().unwrap().to_ascii_uppercase()];
        let to_portal = portals[&to.chars().next().unwrap().to_ascii_uppercase()];
        expect_near(f64::from(profile[0]), f64::from(from_portal), 1., &trace);
        expect_near(
            f64::from(*profile.last().unwrap()),
            f64::from(to_portal),
            1.,
            &trace,
        );
        for height in &profile {
            assert!(*height >= low - 1., "{trace}: {height}");
            assert!(*height <= high + 1., "{trace}: {height}");
        }
    }
}
