//! Port of `test/gurka/test_reproduce_tile_build.cc`.

use std::collections::HashSet;
use std::path::Path;

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::graph_tile_header::K_BIN_COUNT;
use baldr::{GraphId, GraphTile, GraphTileHeader, K_TILE_HASH_BITS};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Relations, buildtiles_with, find_edge};

const NO_OPTIONS: [(&str, &str); 0] = [];

fn header_size() -> usize {
    std::mem::size_of::<GraphTileHeader>()
}

fn assert_tile_equalish(a: &GraphTile, b: &GraphTile) {
    let (ah, bh) = (a.header(), b.header());

    // expected size
    assert_eq!(ah.end_offset(), bh.end_offset());
    let (ab, bb) = (&a.bytes()[..], &b.bytes()[..]);

    // check the first chunk after the header
    let bins_start = bh.edgeinfo_offset() as usize;
    let first_chunk_end = bins_start.min(bb.len());
    assert_eq!(
        ab[header_size()..first_chunk_end],
        bb[header_size()..first_chunk_end]
    );

    // check bins and circles
    for bin_index in 0..K_BIN_COUNT {
        assert_eq!(
            ah.bin_offset(bin_index).unwrap(),
            bh.bin_offset(bin_index).unwrap()
        );
        let a_circles = a.get_bounding_circles(bin_index).unwrap();
        let b_circles = b.get_bounding_circles(bin_index).unwrap();
        for (ac, bc) in a_circles.iter().zip(b_circles) {
            assert_eq!(ac.y_offset(), bc.y_offset());
            assert_eq!(ac.x_offset(), bc.x_offset());
            assert_eq!(ac.radius_index(), bc.radius_index());
        }
        let a_bin = a.get_bin(bin_index).unwrap();
        let b_bin = b.get_bin(bin_index).unwrap();
        for (pos, (x, y)) in a_bin.iter().zip(b_bin).enumerate() {
            assert_eq!(x, y, "Bin[{bin_index}] mismatch at position {pos}");
        }
    }

    // check the stuff after the bins
    let eo = bh.edgeinfo_offset() as usize;
    let end = bh.end_offset() as usize;
    assert_eq!(ab[eo..end], bb[eo..end]);

    // if the header is as expected
    assert_eq!(ah.access_restriction_count(), bh.access_restriction_count());
    assert_eq!(ah.admincount(), bh.admincount());
    assert_eq!(
        ah.complex_restriction_forward_offset(),
        bh.complex_restriction_forward_offset()
    );
    assert_eq!(
        ah.complex_restriction_reverse_offset(),
        bh.complex_restriction_reverse_offset()
    );
    assert_eq!(ah.density(), bh.density());
    assert_eq!(ah.departurecount(), bh.departurecount());
    assert_eq!(ah.directededgecount(), bh.directededgecount());
    assert_eq!(ah.edgeinfo_offset(), bh.edgeinfo_offset());
    assert_eq!(ah.exit_quality(), bh.exit_quality());
    assert_eq!(ah.graphid(), bh.graphid());
    assert_eq!(ah.name_quality(), bh.name_quality());
    assert_eq!(ah.nodecount(), bh.nodecount());
    assert_eq!(ah.routecount(), bh.routecount());
    assert_eq!(ah.signcount(), bh.signcount());
    assert_eq!(ah.speed_quality(), bh.speed_quality());
    assert_eq!(ah.stopcount(), bh.stopcount());
    assert_eq!(ah.bounding_circle_offset(), bh.bounding_circle_offset());
    assert_eq!(ah.has_bounding_circles(), bh.has_bounding_circles());
    assert_eq!(ah.textlist_offset(), bh.textlist_offset());
    assert_eq!(ah.schedulecount(), bh.schedulecount());
    assert_eq!(ah.version(), bh.version());

    // make sure the edges' shape and names match
    for i in 0..ah.directededgecount() as usize {
        let a_info = a.edgeinfo(a.directededge(i).unwrap()).unwrap();
        let b_info = b.edgeinfo(b.directededge(i).unwrap()).unwrap();
        assert_eq!(a_info.encoded_shape(), b_info.encoded_shape());
        assert_eq!(a_info.get_names().unwrap(), b_info.get_names().unwrap());
    }
}

/// Builds the same input twice and checks that the same tile sets are generated.
fn reproducible_build(ascii_map: &str, ways: &gurka::Ways, gridsize: f64) {
    // both tests build into the same work dirs, which gtest runs one after the other
    static WORKDIRS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _serial = WORKDIRS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let build_tiles = |dir: &str| -> Map {
        let layout = map_to_coordinates_default(ascii_map, gridsize);
        let workdir = format!("test/data/gurka_reproduce_tile_build/{dir}");
        buildtiles_with(
            &layout,
            ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            &workdir,
            NO_OPTIONS,
        )
    };
    let first_map = build_tiles("1");
    let second_map = build_tiles("2");

    let first_reader = GraphReader::new(&first_map.config.get_child("mjolnir").unwrap()).unwrap();
    let second_reader = GraphReader::new(&second_map.config.get_child("mjolnir").unwrap()).unwrap();
    let first_tiles = first_reader.get_tile_set();
    assert_eq!(
        first_tiles.len(),
        second_reader.get_tile_set().len(),
        "Got different tiles sets: tile count mismatch"
    );

    // the low 48 bits hash the tile's own data, so the checksum is unique per tile but reproducible
    // across builds; the high 16 bits are a build id, identical across every tile and both builds
    let build_id = first_reader
        .get_graph_tile(first_tiles[0])
        .unwrap()
        .header()
        .build_id();
    for &tile_id in &first_tiles {
        let first_tile = first_reader.get_graph_tile(tile_id).unwrap();
        assert!(
            second_reader.does_tile_exist(tile_id),
            "Tile {tile_id} isn't found in the second tile set"
        );
        let second_tile = second_reader.get_graph_tile(tile_id).unwrap();

        // human readable check
        assert_tile_equalish(&first_tile, &second_tile);
        assert!(first_tile.header().tile_checksum() > 0);
        assert_eq!(
            first_tile.header().tile_checksum(),
            second_tile.header().tile_checksum()
        );
        assert_eq!(first_tile.header().build_id(), build_id);
        assert_eq!(second_tile.header().build_id(), build_id);

        // check that raw tiles are equal
        let raw =
            |t: &GraphTile| t.bytes()[header_size()..t.header().end_offset() as usize].to_vec();
        let (a, b) = (raw(&first_tile), raw(&second_tile));
        if let Some(pos) = a.iter().zip(&b).position(|(x, y)| x != y) {
            panic!("Tile{{{tile_id}}} mismatch at byte position {pos}");
        }
        assert_eq!(a.len(), b.len());
    }
}

#[test]
fn reproducible_build_one_highway() {
    let ways = gurka::ways! { "ABA" => {"highway" => "motorway"} };
    reproducible_build("A-----B", &ways, 100.0);
}

#[test]
fn reproducible_build_big_grid_size() {
    let ascii_map = r"
    A----B----C
    |    .
    D----E----F
    |    . \
    G----H----I";

    // BE and EH are highway=path, so no cars
    // EI is a shortcut that's not accessible to bikes
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "DEF" => {"highway" => "primary"},
        "GHI" => {"highway" => "primary"},
        "ADG" => {"highway" => "motorway"},
        "BE" => {"highway" => "path"},
        "EI" => {"highway" => "path", "bicycle" => "no"},
        "EH" => {"highway" => "path"},
    };
    reproducible_build(ascii_map, &ways, 100_000.0);
}

#[test]
fn tile_checksum_build_id_and_per_tile_hash() {
    let ascii_map = r"
    A----B----C
    |    |
    D----E----F
    |    |
    G----H----I";
    let ways = gurka::ways! {
        "ABC" => {"highway" => "primary"},
        "ADG" => {"highway" => "primary"},
        "DEF" => {"highway" => "secondary"},
        "GHI" => {"highway" => "secondary"},
        "BE" => {"highway" => "residential"},
        "EH" => {"highway" => "residential"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100_000.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_tile_checksum",
        NO_OPTIONS,
    );

    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let tiles = reader.get_tile_set();
    assert!(
        tiles.len() > 1,
        "need multiple tiles to test per-tile uniqueness"
    );

    let mut build_id: Option<u16> = None;
    let mut per_tile_hashes = HashSet::new();
    for tile_id in tiles {
        let tile = reader.get_graph_tile(tile_id).unwrap();
        let header = tile.header();

        // the per-tile hash occupies only the low 48 bits and build_id is set
        assert!(header.tile_checksum() < 1u64 << K_TILE_HASH_BITS);
        assert!(header.build_id() > 0);

        // every tile of the build carries the same build id
        let id = *build_id.get_or_insert(header.build_id());
        assert_eq!(header.build_id(), id);

        per_tile_hashes.insert(header.tile_checksum());
    }

    // the low bits hash each tile's own data, so they vary across tiles rather than mirroring the
    // build id; equal hashes only occur for tiles with identical data
    assert!(per_tile_hashes.len() > 1);
}

#[test]
fn tile_checksum_add_predicted_traffic_refreshes_checksums() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
    };
    let layout = map_to_coordinates_default("A----B----C----D", 100.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_traffic_checksum",
        NO_OPTIONS,
    );
    let tile_dir: String = map.config.get("mjolnir.tile_dir").unwrap();

    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let edge_id = find_edge(&reader, &layout, "BC", "C").0;
    assert!(edge_id.is_valid());
    let tile_id: GraphId = edge_id.tile_base();

    let before = reader.get_graph_tile(tile_id).unwrap();
    let build_id_before = before.header().build_id();
    let hash_before = before.header().tile_checksum();

    // a single CSV row gives the edge free-flow/constrained speeds: level/tileid/edgeindex,ff,cf,
    let traffic_dir = test_utils::resolve("test/data/gurka_traffic_checksum_csv");
    let suffix = GraphTile::file_suffix(tile_id, SUFFIX_NON_COMPRESSED, None).unwrap();
    let csv = Path::new(&traffic_dir).join(suffix).with_extension("csv");
    std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
    std::fs::write(
        &csv,
        format!(
            "{}/{}/{},45,35,\n",
            tile_id.level(),
            tile_id.tileid(),
            edge_id.id()
        ),
    )
    .unwrap();

    mjolnir::add_predicted_speeds::process_traffic_tiles(
        Path::new(&tile_dir),
        Path::new(&traffic_dir),
        false,
        &map.config,
    )
    .unwrap();

    // fresh reader so we read the rewritten tile rather than the cached one
    let updated = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let tile = updated.get_graph_tile(tile_id).unwrap();
    assert_eq!(
        tile.directededge(edge_id.id() as usize)
            .unwrap()
            .free_flow_speed(),
        45,
        "traffic wasn't applied"
    );

    // the rewritten tile got a fresh data hash and the build id was recomputed for the tileset
    assert_ne!(tile.header().tile_checksum(), hash_before);
    assert_ne!(tile.header().build_id(), build_id_before);
}
