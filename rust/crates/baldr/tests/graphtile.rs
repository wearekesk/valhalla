// casts mirror the C++ integer conversions of the binary format
#![allow(clippy::cast_possible_truncation)]

mod common;

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::graph_tile_header::{K_BIN_COUNT, K_BINS_DIM};
use baldr::*;
use bytes::Bytes;
use common::ComplexRestrictionBuilder;

fn suffix(id: GraphId) -> Result<String> {
    GraphTile::file_suffix(id, SUFFIX_NON_COMPRESSED, None)
}

#[test]
fn graphtile_file_suffix() {
    assert_eq!(suffix(GraphId::new(2, 2, 0)).unwrap(), "2/000/000/002.gph");
    assert_eq!(suffix(GraphId::new(4, 2, 0)).unwrap(), "2/000/000/004.gph");
    assert_eq!(suffix(GraphId::new(64799, 1, 0)).unwrap(), "1/064/799.gph");
    assert_eq!(suffix(GraphId::new(49, 0, 0)).unwrap(), "0/000/049.gph");
    assert_eq!(
        suffix(GraphId::new(1_000_000, 3, 1)).unwrap(),
        "3/001/000/000.gph"
    );
    assert!(matches!(
        suffix(GraphId::new(64800, 1, 0)),
        Err(Error::Runtime(_))
    ));
    assert!(matches!(
        suffix(GraphId::new(1337, 6, 0)),
        Err(Error::Runtime(_))
    ));
    assert!(matches!(
        suffix(GraphId::new(1_036_800, 2, 0)),
        Err(Error::Runtime(_))
    ));
    assert!(matches!(
        suffix(GraphId::new(4050, 0, 0)),
        Err(Error::Runtime(_))
    ));
    assert!(matches!(
        suffix(GraphId::new(1_036_800, 3, 0)),
        Err(Error::Runtime(_))
    ));

    let level = TileLevel {
        level: 7,
        importance: RoadClass::Secondary,
        name: "half_degree_is_a_multiple_of_3",
        tiles: midgard::Tiles::new(
            &midgard::AABB2::new(-180.0, -90.0, 180.0, 90.0),
            0.5,
            1,
            true,
        ),
    };
    assert_eq!(
        GraphTile::file_suffix(GraphId::new(1234, 7, 0), ".qux", Some(&level)).unwrap(),
        "7/001/234.qux"
    );
    assert_eq!(
        GraphTile::file_suffix(GraphId::new(123_456, 7, 0), ".qux", Some(&level)).unwrap(),
        "7/123/456.qux"
    );
}

#[test]
fn graphtile_id_from_string() {
    let p = GraphId::from_tile_path;
    assert_eq!(
        p("foo/bar/baz/qux/corge/1/000/002.gph").unwrap(),
        GraphId::new(2, 1, 0)
    );
    assert_eq!(
        p("foo2/8675309/bar/1baz2/qux42corge/1/000/002.gph").unwrap(),
        GraphId::new(2, 1, 0)
    );
    assert_eq!(
        p("foo2/8675309/bar/1baz2/qux42corge/2/001/000/002.gph").unwrap(),
        GraphId::new(1_000_002, 2, 0)
    );
    assert_eq!(
        p("foo2/8675309/bar/1baz2/qux42corge/3/001/000/002.gph").unwrap(),
        GraphId::new(1_000_002, 3, 0)
    );
    assert_eq!(
        p("foo2/8675309/bar/1baz2/qux42corge/3/001/000/002").unwrap(),
        GraphId::new(1_000_002, 3, 0)
    );
    assert_eq!(
        p("2/000/791/317.gph.gz").unwrap(),
        GraphId::new(791_317, 2, 0)
    );
    for bad in [
        "foo2/8675309/bar/1baz2/qux42corge/1/000/002/.gph",
        "foo2/8675309/bar/1baz2/qux42corge/0/004/050.gph",
        "foo/bar/0/004/0-1.gph",
        "foo/bar/1/000/004/001.gph",
        "00/002.gph",
    ] {
        assert!(matches!(p(bad), Err(Error::Runtime(_))), "{bad}");
    }
}

/// A tile holding only a header and edge bins, every other section empty.
fn bins_tile(offsets: &[u32; K_BIN_COUNT], bins: &[GraphId]) -> GraphTile {
    let len = 272 + bins.len() * 8;
    let end = len as u32;
    let mut h = GraphTileHeader::default();
    h.set_edge_bin_offsets(offsets);
    h.set_complex_restriction_forward_offset(end);
    h.set_complex_restriction_reverse_offset(end);
    h.set_edgeinfo_offset(end);
    h.set_textlist_offset(end);
    h.set_lane_connectivity_offset(end);
    h.set_end_offset(end);
    let mut buf = bytemuck::bytes_of(&h).to_vec();
    buf.extend_from_slice(bytemuck::cast_slice(bins));
    GraphTile::new(GraphId::new(0, 2, 0), Bytes::from(buf)).unwrap()
}

#[test]
fn graphtile_bin() {
    let mut offsets: [u32; K_BIN_COUNT] = [
        1, 2, 3, 0, 1, 2, 3, 1, 1, 2, 3, 2, 1, 2, 3, 3, 1, 2, 3, 4, 1, 2, 3, 5, 1,
    ];
    let mut offs = vec![0u32];
    let mut bins = Vec::new();
    let mut offset = 0u32;
    let mut j = 0u64;
    for o in &mut offsets {
        offset += *o;
        offs.push(offset);
        *o = offset;
        // like the C++ test, the bin vector gets `offsets[i]` (the running total) entries; only
        // the prefix covered by the final offset is addressed
        for _ in 0..*o {
            bins.push(GraphId::from_value(j));
            j += 1;
        }
    }
    let used = offsets[K_BIN_COUNT - 1] as usize;
    let t = bins_tile(&offsets, &bins[..used]);
    for i in 0..K_BIN_COUNT {
        let expected = &bins[offs[i] as usize..offs[i + 1] as usize];
        let idx = t.get_bin(i).unwrap();
        let rc = t.get_bin_at(i % K_BINS_DIM, i / K_BINS_DIM).unwrap();
        assert_eq!(expected, idx, "Wrong bin!");
        assert_eq!(expected, rc, "Wrong bin!");
    }
    assert!(t.get_bin(K_BIN_COUNT).is_err());
}

#[test]
fn graph_tile_integrity_size_zero() {
    assert!(matches!(
        GraphTile::new(GraphId::default(), Bytes::new()),
        Err(Error::Runtime(_))
    ));
}

#[test]
fn graph_tile_integrity_size_less_than_header() {
    let size = std::mem::size_of::<GraphTileHeader>() - 1;
    assert!(matches!(
        GraphTile::new(GraphId::default(), Bytes::from(vec![0u8; size])),
        Err(Error::Runtime(_))
    ));
}

#[test]
fn graph_tile_integrity_size_less_than_payload() {
    let tile_size = 10_000usize;
    let mut header = GraphTileHeader::default();
    header.set_end_offset(tile_size as u32 - 1);
    let mut tile_data = vec![0u8; tile_size];
    tile_data[..272].copy_from_slice(bytemuck::bytes_of(&header));
    assert!(matches!(
        GraphTile::new(GraphId::default(), Bytes::from(tile_data)),
        Err(Error::Runtime(_))
    ));
    // the C++ test actually hands over zeroed memory, whose end offset is 0
    assert!(matches!(
        GraphTile::new(GraphId::default(), Bytes::from(vec![0u8; tile_size])),
        Err(Error::Runtime(_))
    ));
}

#[derive(Default)]
struct RestrictionBuilder {
    data: Vec<u8>,
}

impl RestrictionBuilder {
    fn add_restriction(&mut self, from: GraphId, to: GraphId, modes: u16, vias: &[GraphId]) {
        let mut b = ComplexRestrictionBuilder::default();
        b.head.set_from_id(from);
        b.head.set_to_id(to);
        b.head.set_modes(modes);
        if !vias.is_empty() {
            b.set_via_list(vias);
        }
        self.data.extend(b.serialize());
    }
}

fn gid(t: u32) -> GraphId {
    GraphId::new(t, 0, 0)
}

#[test]
fn complex_restriction_view_empty_view() {
    let view = ComplexRestrictionView::new(&[], gid(100), 0xFF, true);
    assert!(view.is_empty());
    assert_eq!(view.iter().count(), 0);
}

#[test]
fn complex_restriction_view_no_matching_restrictions() {
    let mut b = RestrictionBuilder::default();
    b.add_restriction(gid(1), gid(2), 0x1, &[]);
    b.add_restriction(gid(3), gid(4), 0x2, &[]);
    b.add_restriction(gid(5), gid(6), 0x4, &[]);
    let view = ComplexRestrictionView::new(&b.data, gid(100), 0xFF, true);
    assert!(view.is_empty());
    assert!(view.iter().next().is_none());
}

#[test]
fn complex_restriction_view_forward_restrictions() {
    let mut b = RestrictionBuilder::default();
    b.add_restriction(gid(1), gid(100), 0x1, &[]);
    b.add_restriction(gid(2), gid(200), 0x2, &[]);
    b.add_restriction(gid(3), gid(100), 0x4, &[]);
    b.add_restriction(gid(4), gid(100), 0x8, &[]);
    let view = ComplexRestrictionView::new(&b.data, gid(100), 0x5, true);
    assert!(!view.is_empty());
    let results: Vec<_> = view.iter().collect();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].to_graphid(), gid(100));
    assert_eq!(results[0].from_graphid(), gid(1));
    assert_eq!(results[1].to_graphid(), gid(100));
    assert_eq!(results[1].from_graphid(), gid(3));
}

#[test]
fn complex_restriction_view_reverse_restrictions() {
    let mut b = RestrictionBuilder::default();
    b.add_restriction(gid(100), gid(1), 0x1, &[]);
    b.add_restriction(gid(200), gid(2), 0x2, &[]);
    b.add_restriction(gid(100), gid(3), 0x4, &[]);
    let view = ComplexRestrictionView::new(&b.data, gid(100), 0xFF, false);
    assert!(!view.is_empty());
    let results: Vec<_> = view.iter().collect();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].from_graphid(), gid(100));
    assert_eq!(results[1].from_graphid(), gid(100));
}

#[test]
fn complex_restriction_view_view_interface_methods() {
    let mut b = RestrictionBuilder::default();
    b.add_restriction(gid(1), gid(100), 0x1, &[]);
    b.add_restriction(gid(2), gid(100), 0x2, &[]);
    let view = ComplexRestrictionView::new(&b.data, gid(100), 0xFF, true);
    assert!(!view.is_empty());
    let first = view.iter().next().unwrap();
    assert_eq!(first.from_graphid(), gid(1));
}

#[test]
fn complex_restriction_view_iterator_increment() {
    let mut b = RestrictionBuilder::default();
    b.add_restriction(gid(1), gid(100), 0x1, &[]);
    b.add_restriction(gid(2), gid(100), 0x2, &[]);
    b.add_restriction(gid(3), gid(100), 0x4, &[]);
    let view = ComplexRestrictionView::new(&b.data, gid(100), 0xFF, true);
    let mut it = view.iter();
    assert_eq!(it.next().unwrap().from_graphid(), gid(1));
    assert_eq!(it.next().unwrap().from_graphid(), gid(2));
    assert_eq!(it.next().unwrap().from_graphid(), gid(3));
    assert!(it.next().is_none());
}

#[test]
fn complex_restriction_view_mode_filtering() {
    let mut b = RestrictionBuilder::default();
    b.add_restriction(gid(1), gid(100), 0x1, &[]);
    b.add_restriction(gid(2), gid(100), 0x2, &[]);
    b.add_restriction(gid(3), gid(100), 0x4, &[]);
    b.add_restriction(gid(4), gid(100), 0x8, &[]);
    b.add_restriction(gid(5), gid(100), 0x1F, &[]);
    let count = |modes| {
        ComplexRestrictionView::new(&b.data, gid(100), modes, true)
            .iter()
            .count()
    };
    assert_eq!(count(0x1), 2);
    assert_eq!(count(0x2), 2);
    assert_eq!(count(0x3), 3);
}

#[test]
fn complex_restriction_view_skips_vias() {
    let mut b = RestrictionBuilder::default();
    b.add_restriction(gid(1), gid(100), 0x1, &[gid(7), gid(8)]);
    b.add_restriction(gid(2), gid(100), 0x1, &[]);
    let found: Vec<_> = ComplexRestrictionView::new(&b.data, gid(100), 0x1, true)
        .iter()
        .collect();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].vias().collect::<Vec<_>>(), vec![gid(7), gid(8)]);
    assert_eq!(found[1].from_graphid(), gid(2));
}
