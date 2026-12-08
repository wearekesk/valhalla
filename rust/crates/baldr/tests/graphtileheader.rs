//! Port of test/graphtileheader.cc.

use baldr::graph_tile_header::{K_BIN_COUNT, K_MAX_QUALITY_MEASURE, VALHALLA_VERSION};
use baldr::{
    GraphId, GraphTileHeader, K_MAX_DENSITY, K_MAX_TRANSFERS, K_MAX_TRANSIT_DEPARTURES,
    K_MAX_TRANSIT_ROUTES, K_MAX_TRANSIT_SCHEDULES, K_MAX_TRANSIT_STOPS,
};
use midgard::PointLL;

#[test]
fn graphtile_header_test_write_read() {
    let mut hdr = GraphTileHeader::default();

    let tile_id = GraphId::new(2555, 2, 0);
    hdr.set_graphid(tile_id);
    assert_eq!(hdr.graphid(), tile_id);

    hdr.set_date_created(12345);
    assert_eq!(hdr.date_created(), 12345);

    let base = PointLL::new(
        f64::from(tile_id.tileid() % 1440) * 0.25 - 180.0,
        f64::from(tile_id.tileid() / 1440) * 0.25 - 90.0,
    );
    hdr.set_base_ll(base);
    assert_eq!(hdr.base_ll(), base);

    let version = "3.99.99-3a4fe6b";
    hdr.set_version(&format!("{version}more_characters"));
    assert_eq!(hdr.version(), version);

    hdr.set_dataset_id(5678);
    assert_eq!(hdr.dataset_id(), 5678);

    hdr.set_density(5);
    assert_eq!(hdr.density(), 5);
    hdr.set_density(K_MAX_DENSITY + 10);
    assert_eq!(hdr.density(), K_MAX_DENSITY);

    hdr.set_name_quality(5);
    assert_eq!(hdr.name_quality(), 5);
    hdr.set_name_quality(K_MAX_QUALITY_MEASURE + 10);
    assert_eq!(hdr.name_quality(), K_MAX_QUALITY_MEASURE);

    hdr.set_speed_quality(5);
    assert_eq!(hdr.speed_quality(), 5);
    hdr.set_speed_quality(K_MAX_QUALITY_MEASURE + 10);
    assert_eq!(hdr.speed_quality(), K_MAX_QUALITY_MEASURE);

    hdr.set_exit_quality(5);
    assert_eq!(hdr.exit_quality(), 5);
    hdr.set_exit_quality(K_MAX_QUALITY_MEASURE + 10);
    assert_eq!(hdr.exit_quality(), K_MAX_QUALITY_MEASURE);

    hdr.set_nodecount(55511);
    assert_eq!(hdr.nodecount(), 55511);
    hdr.set_transitioncount(555);
    assert_eq!(hdr.transitioncount(), 555);
    hdr.set_directededgecount(55511);
    assert_eq!(hdr.directededgecount(), 55511);
    hdr.set_signcount(55511);
    assert_eq!(hdr.signcount(), 55511);
    hdr.set_access_restriction_count(55511);
    assert_eq!(hdr.access_restriction_count(), 55511);
    hdr.set_admincount(55511);
    assert_eq!(hdr.admincount(), 55511);

    hdr.set_departurecount(555).unwrap();
    assert_eq!(hdr.departurecount(), 555);
    assert!(
        hdr.set_departurecount(K_MAX_TRANSIT_DEPARTURES + 1)
            .is_err()
    );
    hdr.set_stopcount(555).unwrap();
    assert_eq!(hdr.stopcount(), 555);
    assert!(hdr.set_stopcount(K_MAX_TRANSIT_STOPS + 1).is_err());
    hdr.set_routecount(555).unwrap();
    assert_eq!(
        hdr.routecount(),
        555,
        "Header transit route count test failed"
    );
    assert!(hdr.set_routecount(K_MAX_TRANSIT_ROUTES + 1).is_err());
    hdr.set_schedulecount(555).unwrap();
    assert_eq!(
        hdr.schedulecount(),
        555,
        "Header transit schedule count test failed"
    );
    assert!(hdr.set_schedulecount(K_MAX_TRANSIT_SCHEDULES + 1).is_err());
    hdr.set_transfercount(555).unwrap();
    assert_eq!(
        hdr.transfercount(),
        555,
        "Header transit transfer count test failed"
    );
    assert!(hdr.set_transfercount(K_MAX_TRANSFERS + 1).is_err());

    hdr.set_complex_restriction_forward_offset(55511);
    assert_eq!(hdr.complex_restriction_forward_offset(), 55511);
    hdr.set_complex_restriction_reverse_offset(55511);
    assert_eq!(hdr.complex_restriction_reverse_offset(), 55511);
    hdr.set_edgeinfo_offset(55511);
    assert_eq!(hdr.edgeinfo_offset(), 55511);
    hdr.set_textlist_offset(55511);
    assert_eq!(hdr.textlist_offset(), 55511);

    let mut offsets = [0u32; K_BIN_COUNT];
    offsets[10] = 66666;
    hdr.set_edge_bin_offsets(&offsets);
    assert_eq!(
        hdr.bin_offset(10).unwrap().1,
        66666,
        "Header edge bin offset test failed"
    );
    assert!(hdr.bin_offset(K_BIN_COUNT + 1).is_err());

    let checksum: u64 = 24_189_014;
    hdr.set_raw_checksum(checksum);
    assert_eq!(hdr.tile_checksum(), checksum);
}

#[test]
fn graphtile_header_build_id_and_layout() {
    let mut hdr = GraphTileHeader::default();
    assert_eq!(hdr.version(), VALHALLA_VERSION);
    hdr.set_raw_checksum((0xbeef_u64 << 48) | 0x1234);
    assert_eq!(hdr.build_id(), 0xbeef);
    assert_eq!(hdr.tile_checksum(), 0x1234);

    hdr.set_end_offset(0xAABB_CCDD);
    hdr.set_transitioncount(0x3F_FFFF);
    hdr.set_turnlane_count(7);
    let raw: [u8; 272] = bytemuck::cast(hdr);
    assert_eq!(
        u32::from_le_bytes(raw[224..228].try_into().unwrap()),
        0xAABB_CCDD
    );
    assert_eq!(
        u32::from_le_bytes(raw[48..52].try_into().unwrap()),
        0x3F_FFFF
    );
    assert_eq!(u32::from_le_bytes(raw[52..56].try_into().unwrap()), 7);
    assert_eq!(
        u64::from_le_bytes(raw[88..96].try_into().unwrap()),
        (0xbeef_u64 << 48) | 0x1234
    );
}
