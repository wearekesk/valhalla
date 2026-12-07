//! Port of `test/compression.cc`.

use baldr::wave1::compression_utils::{
    deflate, inflate, CallbackError, SrcChunk, Z_BEST_COMPRESSION,
};

fn deflate_message(message: &str) -> (bool, Vec<u8>) {
    let mut src = Some(message.as_bytes().to_vec());
    let mut deflated = Vec::new();
    let ok = deflate(
        || {
            Ok(SrcChunk {
                data: src.take().unwrap_or_default(),
                finish: true,
            })
        },
        |b: &[u8]| {
            deflated.extend_from_slice(b);
            Ok(())
        },
        Z_BEST_COMPRESSION,
        true,
    );
    (ok, deflated)
}

fn inflate_from(data: &[u8]) -> (bool, Vec<u8>) {
    let mut src = Some(data.to_vec());
    let mut inflated = Vec::new();
    let ok = inflate(
        || Ok(src.take().unwrap_or_default()),
        |b: &[u8]| {
            inflated.extend_from_slice(b);
            Ok(())
        },
    );
    (ok, inflated)
}

#[test]
fn compression_roundtrip() {
    let (ok, deflated) = deflate_message("message in a gzipped bottle");
    assert!(ok, "Can't write gzipped string");
    let (ok, inflated) = inflate_from(&deflated);
    assert!(ok, "failed to inflate string");
    assert_eq!(
        inflated, b"message in a gzipped bottle",
        "decompressed doesn't match string before compression"
    );
}

#[test]
fn compression_fail_deflate() {
    let deflate_src_fail =
        || -> Result<SrcChunk, CallbackError> { Err("you cant catch me".into()) };
    let deflate_dst_fail =
        |_: &[u8]| -> Result<(), CallbackError> { Err("im the gingerbread man".into()) };

    let mut dst = Vec::new();
    assert!(
        !deflate(
            deflate_src_fail,
            |b: &[u8]| {
                dst.extend_from_slice(b);
                Ok(())
            },
            Z_BEST_COMPRESSION,
            true
        ),
        "src should fail"
    );
    let mut src = Some(b"who cares".to_vec());
    assert!(
        !deflate(
            || Ok(SrcChunk {
                data: src.take().unwrap_or_default(),
                finish: true
            }),
            deflate_dst_fail,
            Z_BEST_COMPRESSION,
            true
        ),
        "dst should fail"
    );
}

#[test]
fn compression_fail_inflate() {
    let inflate_src_fail = || -> Result<Vec<u8>, CallbackError> { Err("you cant catch me".into()) };
    let bad = b"this isn't gzipped".to_vec();
    let inflate_src_fail2 = || -> Result<Vec<u8>, CallbackError> { Ok(bad.clone()) };
    // nothing to do, simulates 'cannot inflate' - reproducible if no disk space
    let inflate_src_fail3 = || -> Result<Vec<u8>, CallbackError> { Ok(Vec::new()) };
    let inflate_dst_fail =
        |_: &[u8]| -> Result<(), CallbackError> { Err("im the gingerbread man".into()) };

    // we do need some deflated stuff
    let (ok, deflated) = deflate_message("message in a gzipped bottle");
    assert!(ok, "Can't write gzipped string");

    let mut inflated = Vec::new();
    let mut sink = |b: &[u8]| -> Result<(), CallbackError> {
        inflated.extend_from_slice(b);
        Ok(())
    };
    assert!(!inflate(inflate_src_fail, &mut sink), "src should fail");
    assert!(!inflate(inflate_src_fail2, &mut sink), "src should fail");
    let mut src = Some(deflated);
    assert!(
        !inflate(|| Ok(src.take().unwrap_or_default()), inflate_dst_fail),
        "dst should fail"
    );
    let inflate_result = inflate(inflate_src_fail3, &mut sink);
    assert!(!inflate_result);
}

// Rust-only: zlib framing and input that arrives in small chunks.
#[test]
fn compression_zlib_and_chunked_input() {
    use baldr::wave1::compression_utils::{deflate_bytes, inflate_bytes};
    let message: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
    for gzip in [true, false] {
        let deflated = deflate_bytes(&message, 6, gzip).unwrap();
        assert_eq!(inflate_bytes(&deflated).unwrap(), message);
        let mut chunks = deflated
            .chunks(7)
            .map(<[u8]>::to_vec)
            .collect::<Vec<_>>()
            .into_iter();
        let mut out = Vec::new();
        assert!(inflate(
            || Ok(chunks.next().unwrap_or_default()),
            |b: &[u8]| {
                out.extend_from_slice(b);
                Ok(())
            }
        ));
        assert_eq!(out, message);
    }
}
