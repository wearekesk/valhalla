//! Decoding of the committed `test/pinpoints/*.pbf` requests.

use std::path::PathBuf;

/// `Api::ParseFromString`, which tolerates fields of a stale wire type (some pinpoints were
/// written with an older schema).
pub fn decode_api(bytes: &[u8]) -> proto::Api {
    proto::lenient::decode(bytes).unwrap()
}

pub fn load_pinpoint(rel: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .join(rel),
    )
    .unwrap()
}
