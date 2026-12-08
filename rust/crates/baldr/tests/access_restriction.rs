use baldr::*;

#[test]
fn access_restrictions_sizeof_check() {
    assert_eq!(std::mem::size_of::<AccessRestriction>(), 16);
}

#[test]
fn access_restriction_json() {
    let res = AccessRestriction::new(
        3,
        AccessType::MaxHeight,
        u32::from(K_AUTO_ACCESS | K_TRUCK_ACCESS),
        450,
        false,
    );
    let mut w = json::WriterWrapper::new(256);
    w.set_precision(3);
    res.json(&mut w);
    assert_eq!(
        w.get_buffer(),
        concat!(
            r#"{"type":"max_height","edge_index":3,"bus":false,"car":true,"emergency":false,"#,
            r#""HOV":false,"pedestrian":false,"taxi":false,"truck":true,"wheelchair":false,"#,
            r#""moped":false,"motorcycle":false,"except_destination":false,"value":4.5}"#
        )
    );
}
