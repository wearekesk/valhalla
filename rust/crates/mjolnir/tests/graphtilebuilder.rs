//! Port of `test/graphtilebuilder.cc`, plus a byte round trip of the committed C++ tiles.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::items_after_statements
)]

use std::path::{Path, PathBuf};

use baldr::bounding_circle::DiscretizedBoundingCircle;
use baldr::edge_info::{EdgeInfoInner, K_ELEVATION_BIN_SIZE};
use baldr::graph_tile_header::{K_BIN_COUNT, K_BINS_DIM};
use baldr::graphconstants::TaggedValue;
use baldr::predicted_speeds::{K_BUCKETS_PER_WEEK, compress_speed_buckets};
use baldr::{DirectedEdge, GraphId, GraphTile, GraphTileHeader, TileHierarchy};
use bytes::Bytes;
use midgard::PointLL;
use mjolnir::graphtilebuilder::{Bins, GraphTileBuilder, Tweeners, empty_bins, read_tile};

fn source_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn no_bin_dir() -> PathBuf {
    source_dir().join("test/data/bin_tiles/no_bin")
}

fn s(v: &str) -> Vec<u8> {
    v.as_bytes().to_vec()
}

#[test]
fn graph_tile_builder_test_duplicate_edge_info() {
    let dir = tempfile::tempdir().unwrap();
    let mut test = GraphTileBuilder::new(dir.path(), GraphId::new(0, 2, 0), false, true).unwrap();
    test.directededges().push(DirectedEdge::default());
    let shape1 = [PointLL::new(0.0, 0.0), PointLL::new(1.0, 1.0)];
    test.add_edge_info(
        0,
        GraphId::new(0, 2, 0),
        GraphId::new(0, 2, 1),
        1234,
        555.0,
        0,
        120,
        &shape1,
        &[s("einzelweg")],
        &[s("1xyz tunnel")],
        &[],
        0,
        false,
    );
    assert_eq!(test.edge_offset_map_len(), 1);
    let shape2 = [PointLL::new(1.0, 1.0), PointLL::new(0.0, 0.0)];
    test.add_edge_info(
        0,
        GraphId::new(0, 2, 1),
        GraphId::new(0, 2, 0),
        1234,
        555.0,
        0,
        120,
        &shape2,
        &[s("einzelweg")],
        &[s("1xyz tunnel")],
        &[],
        0,
        false,
    );
    assert_eq!(test.edge_offset_map_len(), 1);
    test.store_tile_data().unwrap();

    let test2 = GraphTileBuilder::new(dir.path(), GraphId::new(0, 2, 0), false, true).unwrap();
    let tile = test2.tile().unwrap();
    let ei = tile.edgeinfo(tile.directededge(0).unwrap()).unwrap();
    assert!((ei.mean_elevation() - 555.0).abs() <= K_ELEVATION_BIN_SIZE);
    assert_eq!(ei.speed_limit(), 120);
    assert_eq!(ei.get_names().unwrap(), vec!["einzelweg".to_string()]);
    let tagged = ei.get_tagged_values().unwrap();
    assert_eq!(tagged, vec![b"1xyz tunnel".to_vec()]);
    let nt = ei.get_names_and_types(false).unwrap();
    assert_eq!(nt.len(), 1);
    assert_eq!(nt[0].0, "einzelweg");
    assert!(!nt[0].1);
    assert_eq!(nt[0].2, 0);
    let tags = ei.get_tags().unwrap();
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0].0, TaggedValue::Tunnel);
    assert_eq!(tags[0].1, b"xyz tunnel".to_vec());
    let names = ei.get_names_with_tagged(false).unwrap();
    assert_eq!(names.len(), nt.len());
    for (i, n) in names.iter().enumerate() {
        assert_eq!(nt[i].0, n.0);
        assert!(!n.1);
    }
    let nt = ei.get_names_and_types(true).unwrap();
    let names = ei.get_names_with_tagged(true).unwrap();
    assert_eq!(nt.len(), 2);
    assert_eq!(names.len(), nt.len());
    for (i, n) in names.iter().enumerate() {
        assert_eq!(nt[i].0, n.0);
        assert_eq!(nt[i].1, n.1);
    }
}

fn load(dir: &Path, id: GraphId) -> GraphTile {
    read_tile(dir, id).unwrap().expect("tile exists")
}

fn assert_tile_equalish(
    a: &GraphTile,
    b: &GraphTile,
    difference: usize,
    bins: &Bins,
    bounding_circles: bool,
) {
    let padded = !difference.is_multiple_of(8);
    let (ah, bh) = (a.header(), b.header());
    assert_eq!(
        ah.end_offset() as usize + difference + if padded { 4 } else { 0 },
        bh.end_offset() as usize
    );
    let hs = std::mem::size_of::<GraphTileHeader>();
    let first_chunk = b.edge_bins().as_ptr() as usize - b.bytes().as_ptr() as usize - hs;
    assert_eq!(
        &a.bytes()[hs..hs + first_chunk],
        &b.bytes()[hs..hs + first_chunk]
    );
    let n = (ah.end_offset() - ah.edgeinfo_offset()) as usize;
    assert_eq!(
        &a.bytes()[ah.edgeinfo_offset() as usize..][..n],
        &b.bytes()[bh.edgeinfo_offset() as usize..][..n]
    );
    let d = difference as u32;
    assert_eq!(ah.access_restriction_count(), bh.access_restriction_count());
    assert_eq!(ah.admincount(), bh.admincount());
    assert_eq!(
        ah.complex_restriction_forward_offset() + d,
        bh.complex_restriction_forward_offset()
    );
    assert_eq!(
        ah.complex_restriction_reverse_offset() + d,
        bh.complex_restriction_reverse_offset()
    );
    assert_eq!(ah.density(), bh.density());
    assert_eq!(ah.departurecount(), bh.departurecount());
    assert_eq!(ah.directededgecount(), bh.directededgecount());
    assert_eq!(ah.edgeinfo_offset() + d, bh.edgeinfo_offset());
    assert_eq!(ah.exit_quality(), bh.exit_quality());
    assert_eq!(ah.graphid(), bh.graphid());
    assert_eq!(ah.name_quality(), bh.name_quality());
    assert_eq!(ah.nodecount(), bh.nodecount());
    assert_eq!(ah.routecount(), bh.routecount());
    assert_eq!(ah.signcount(), bh.signcount());
    assert_eq!(ah.speed_quality(), bh.speed_quality());
    assert_eq!(ah.stopcount(), bh.stopcount());
    assert_eq!(ah.textlist_offset() + d, bh.textlist_offset());
    assert_eq!(ah.schedulecount(), bh.schedulecount());
    assert_eq!(ah.version(), bh.version());
    for i in 0..ah.directededgecount() as usize {
        let ai = a.edgeinfo(a.directededge(i).unwrap()).unwrap();
        let bi = b.edgeinfo(b.directededge(i).unwrap()).unwrap();
        assert_eq!(ai.encoded_shape(), bi.encoded_shape());
        assert_eq!(ai.get_names().unwrap(), bi.get_names().unwrap());
    }
    assert_eq!(bh.has_bounding_circles(), bounding_circles);
    for (i, more) in bins.iter().enumerate() {
        let bin = b.get_bin_at(i % K_BINS_DIM, i / K_BINS_DIM).unwrap();
        let circles = b.get_bounding_circles(i).unwrap();
        assert_eq!(circles.is_empty(), !bounding_circles);
        assert_eq!(circles.len(), if bounding_circles { bin.len() } else { 0 });
        let offset = bin.len() - more.len();
        for (j, (id, circle)) in more.iter().enumerate() {
            assert_eq!(bin[j + offset], *id);
            if bounding_circles {
                assert_eq!(
                    circles[j + offset],
                    *circle,
                    "Bounding circle mismatch at bin {i}, circle {j}"
                );
            }
        }
    }
}

fn zero_checksum(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes[88..96].fill(0);
    bytes
}

fn add_bin_test(build_bounding_circles: bool) {
    for (file, tileid) in [("501/522.gph", 501_522u32), ("501/523.gph", 501_523)] {
        let id = GraphId::new(tileid, 2, 0);
        let t = load(&no_bin_dir(), id);
        let out = tempfile::tempdir().unwrap();
        let bin_dir = out.path();

        let mut bins = empty_bins();
        GraphTileBuilder::add_bins(bin_dir, &t, &bins, build_bounding_circles).unwrap();
        let obytes = std::fs::read(no_bin_dir().join("2/000").join(file)).unwrap();
        let nbytes = std::fs::read(bin_dir.join("2/000").join(file)).unwrap();
        assert_eq!(
            zero_checksum(obytes),
            zero_checksum(nbytes),
            "Old tile and new tile should be the same if not adding any bins"
        );

        for bin in &mut bins {
            bin.push((
                GraphId::new(tileid, 2, 0),
                DiscretizedBoundingCircle::default(),
            ));
        }
        GraphTileBuilder::add_bins(bin_dir, &t, &bins, build_bounding_circles).unwrap();
        let per = 8 + if build_bounding_circles { 4 } else { 0 };
        let mut increase = K_BIN_COUNT * per;
        assert_tile_equalish(
            &t,
            &load(bin_dir, id),
            increase,
            &bins,
            build_bounding_circles,
        );

        for bin in &mut bins {
            bin.push((
                GraphId::new(tileid, 2, 1),
                DiscretizedBoundingCircle::default(),
            ));
        }
        GraphTileBuilder::add_bins(bin_dir, &t, &bins, build_bounding_circles).unwrap();
        increase += K_BIN_COUNT * per;
        assert_tile_equalish(
            &t,
            &load(bin_dir, id),
            increase,
            &bins,
            build_bounding_circles,
        );

        let t2 = load(bin_dir, id);
        GraphTileBuilder::add_bins(bin_dir, &t2, &bins, build_bounding_circles).unwrap();
        assert_tile_equalish(
            &t2,
            &load(bin_dir, id),
            increase,
            &bins,
            build_bounding_circles,
        );
    }
}

// INSTANTIATE_TEST_SUITE_P(With_Without_BoundingCircles, AddBinTest, Values(false, true))
#[test]
fn add_bin_test_test_add_bins() {
    for build_bounding_circles in [false, true] {
        add_bin_test(build_bounding_circles);
    }
}

fn base_tile_with_edges(
    dir: &Path,
    count: u32,
    names: impl Fn(u32) -> (u64, f32, u32, u32, Vec<PointLL>, String),
) {
    let mut b = GraphTileBuilder::new(dir, GraphId::new(0, 2, 0), false, true).unwrap();
    for i in 0..count {
        b.directededges().push(DirectedEdge::default());
        let (wayid, elev, bn, spd, shape, name) = names(i);
        b.add_edge_info(
            i,
            GraphId::new(0, 2, i),
            GraphId::new(0, 2, i + 1),
            wayid,
            elev,
            bn,
            spd,
            &shape,
            &[name.into_bytes()],
            &[],
            &[],
            0,
            false,
        );
    }
    b.store_tile_data().unwrap();
}

#[test]
fn graph_tile_builder_test_duplicate_predicted_speeds() {
    let dir = tempfile::tempdir().unwrap();
    base_tile_with_edges(dir.path(), 3, |i| {
        let f = i as f64;
        (
            u64::from(1111 * (i + 1)),
            100.5 * (i + 1) as f32,
            i + 1,
            60 + 10 * i,
            vec![PointLL::new(f, f), PointLL::new(f + 1.0, f + 1.0)],
            ["edge_one", "edge_two", "edge_three"][i as usize].to_string(),
        )
    });
    let mut b = GraphTileBuilder::new(dir.path(), GraphId::new(0, 2, 0), true, true).unwrap();
    let c1 = compress_speed_buckets(&vec![20.0f32; K_BUCKETS_PER_WEEK as usize]);
    let c2 = compress_speed_buckets(&vec![30.0f32; K_BUCKETS_PER_WEEK as usize]);
    b.add_predicted_speed(0, &c1, 256).unwrap();
    b.add_predicted_speed(1, &c2, 256).unwrap();
    b.add_predicted_speed(2, &c2, 256).unwrap();
    assert_eq!(b.speed_profile_count(), 2);
    let edges = b.directededges().clone();
    b.update_predicted_speeds(&edges).unwrap();

    let t = load(dir.path(), GraphId::new(0, 2, 0));
    let ps = baldr::predicted_speeds::PredictedSpeeds::new(
        t.predicted_speed_offsets(),
        t.predicted_speed_profiles(),
    );
    assert!((ps.speed(0, 0) - 20.0).abs() < 0.1);
    assert!((ps.speed(1, 0) - 30.0).abs() < 0.1);
    assert!((ps.speed(2, 0) - 30.0).abs() < 0.1);
    let off = t.predicted_speed_offsets();
    assert_ne!(off[0], off[1]);
    assert_eq!(off[1], off[2]);
}

#[test]
fn graph_tile_builder_test_duplicate_predicted_speed_small_hint() {
    const EDGE_COUNT: u32 = 100;
    const UNIQUE: u32 = 50;
    let dir = tempfile::tempdir().unwrap();
    base_tile_with_edges(dir.path(), EDGE_COUNT, |i| {
        (
            u64::from(1000 + i),
            100.0,
            i,
            60,
            vec![
                PointLL::new(0.0, f64::from(i as f32)),
                PointLL::new(1.0, f64::from(i as f32)),
            ],
            format!("edge_{i}"),
        )
    });
    let mut b = GraphTileBuilder::new(dir.path(), GraphId::new(0, 2, 0), true, true).unwrap();
    let profiles: Vec<_> = (0..UNIQUE)
        .map(|i| compress_speed_buckets(&vec![10.0 + i as f32; K_BUCKETS_PER_WEEK as usize]))
        .collect();
    for i in 0..EDGE_COUNT {
        b.add_predicted_speed(i, &profiles[(i % UNIQUE) as usize], 1)
            .unwrap();
    }
    assert_eq!(b.speed_profile_count(), UNIQUE as usize);
    let edges = b.directededges().clone();
    b.update_predicted_speeds(&edges).unwrap();
    let t = load(dir.path(), GraphId::new(0, 2, 0));
    let ps = baldr::predicted_speeds::PredictedSpeeds::new(
        t.predicted_speed_offsets(),
        t.predicted_speed_profiles(),
    );
    for i in 0..EDGE_COUNT {
        let expected = 10.0 + (i % UNIQUE) as f32;
        assert!(
            (ps.speed(i, 0) - expected).abs() < 0.5,
            "Edge {i} has wrong predicted speed"
        );
    }
    let off = t.predicted_speed_offsets();
    for i in UNIQUE..EDGE_COUNT {
        assert_eq!(off[i as usize], off[(i % UNIQUE) as usize]);
    }
}

/// `fake_tile`: one or two edges sharing an edge info with the given shape.
fn fake_tile(encoded_shape5: &str) -> GraphTile {
    let shape: Vec<PointLL> = midgard::encoded::decode(encoded_shape5.as_bytes(), 1e-6).unwrap();
    let e = midgard::encoded::encode7_default(&shape);
    let level = TileHierarchy::levels().last().unwrap();
    let tiles = &level.tiles;
    let id = GraphId::new(tiles.tile_id(&shape[0]) as u32, u32::from(level.level), 0);
    let end_tile = tiles.tile_id(&shape[shape.len() - 1]) as u32;
    let edge_count: u32 = 1 + u32::from(id.tileid() == end_tile);

    let mut header = GraphTileHeader::default();
    header.set_graphid(id);
    header.set_directededgecount(edge_count);
    let mut body = Vec::new();
    let mut edges = vec![DirectedEdge::default(); edge_count as usize];
    for edge in &mut edges {
        *edge = bytemuck::Zeroable::zeroed();
    }
    edges[0].set_forward(true);
    body.extend_from_slice(bytemuck::cast_slice(&edges));
    let mut inner = EdgeInfoInner::default();
    inner.set_encoded_shape_size(e.len() as u32);
    let eo = 272 + body.len() as u32;
    body.extend_from_slice(bytemuck::bytes_of(&inner));
    body.extend_from_slice(&e);
    while !body.len().is_multiple_of(8) {
        body.push(0);
    }
    let end = 272 + body.len() as u32;
    header.set_complex_restriction_forward_offset(eo);
    header.set_complex_restriction_reverse_offset(eo);
    header.set_edgeinfo_offset(eo);
    header.set_textlist_offset(end);
    header.set_lane_connectivity_offset(end);
    header.set_end_offset(end);
    let mut data = bytemuck::bytes_of(&header).to_vec();
    data.extend_from_slice(&body);
    GraphTile::new(id, Bytes::from(data)).unwrap()
}

#[test]
fn graph_tile_builder_test_bin_edges() {
    let encoded_shape5 = "gsoyLcpczmFgJOsMzAwGtDmDtEmApG|@tE|EdF~PjKlRjLbKhLrJnTdD`\\oEz`@wAlJKjVnHfMpRbQdQbRvTtNrM~ShNdZ|HjLfCbPfIbGdNxBjOyBjPOnJm@rDvD~BbFxFzA|IjAdEdFy@tOqBbPv@`HfHj`@pGxMtNbFlUjBtNvMhLbQfOxLhNzVTrFkGhMsQ|J_N{AqKkBqRxCoZpGu^jLqMz@sQwCmPmJwLgNcHePwIqG{KOoLvCsLbGeUpGm`@l@}_@jBeZmA}[aQs_@gd@gOyVosAqf@gYkLub@m@{LgCkFz@sBvDKrEjApH~Er[hOha@hIfc@i@pHaIrPyMng@mF~^kA~\\h@zVtCnHrFzAlUtE~@hBv@rFqBb\\?xVdEjV}@hM?tOvClJmAdEwCvD_b@|SuKbGiGpH_JtOsOvXyBvMbBtOlAtO}EdF}GjA_QhBiKjBsHxLoGtYkGdd@yJbf@fAxWvEtO]fCcFl@{ZlJcKnI{@lJtDpH`I|J~GbFtG|@hCz@MtEoCxB_QpGmKdE_KtPyAdO~BvNUdEyBxB_HjB{NxBwOxAuHrFwF~IXjLbDjKbKbFnIzArBvDwAdE{GtEyE|IElJ~B`H_AvCyDjBgH?mRgDy`@]{OtDaKxLiCvNiFjLgMxL_XdPgr@re@yi@vb@mWrQuFjKqHnSuH|JiGlJqAfDbAtE~A~GgBdFyKlJy[xWqMvMqTlKoPfCeKiBkHeF}E{KoD{JaLsGwSeEg~BqR";
    let decoded: Vec<PointLL> = midgard::encoded::decode(encoded_shape5.as_bytes(), 1e-6).unwrap();
    let encoded7 = midgard::encoded::encode7_default(&decoded);
    let fake = fake_tile(encoded_shape5);
    let info = fake.edgeinfo(fake.directededge(0).unwrap()).unwrap();
    assert_eq!(info.encoded_shape(), encoded7.as_slice());
    let mut tweeners = Tweeners::new();
    GraphTileBuilder::bin_edges(&fake, &mut tweeners, false).unwrap();
    assert_eq!(
        tweeners.len(),
        1,
        "This edge leaves a tile for 1 other tile and comes back."
    );
}

/// The committed C++-built tiles re-serialize byte-identically through the builder.
#[test]
fn round_trip_committed_tiles() {
    for (file, tileid) in [("501/522.gph", 501_522u32), ("501/523.gph", 501_523)] {
        let id = GraphId::new(tileid, 2, 0);
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("2/000").join(file);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::copy(no_bin_dir().join("2/000").join(file), &dst).unwrap();
        let mut b = GraphTileBuilder::new(dir.path(), id, true, true).unwrap();
        b.store_tile_data().unwrap();
        let original = std::fs::read(no_bin_dir().join("2/000").join(file)).unwrap();
        let rebuilt = std::fs::read(&dst).unwrap();
        assert_eq!(original.len(), rebuilt.len(), "{file}");
        assert_eq!(
            zero_checksum(original.clone()),
            zero_checksum(rebuilt.clone()),
            "{file}"
        );
        // the low 48 bits are the MD5 hash of the body; the stored hash is recomputed exactly
        let hash = mjolnir::graphtilebuilder::tile_data_hash(&original[272..]);
        let rebuilt_header: GraphTileHeader = bytemuck::pod_read_unaligned(&rebuilt[..272]);
        assert_eq!(rebuilt_header.tile_checksum(), hash);
    }
}
