//! The `GraphTile::CacheTileURL` cases of `test/graphtile.cc` (`GraphTileIntegrity`): a body that
//! is not a tile is neither returned nor cached, a valid one is cached under its file suffix.

use baldr::GraphTile;
use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::graph_tile_header::GraphTileHeader;
use tile_store::http::{HttpSource, HttpSourceOptions};
use tile_store::{AsyncTileSource, GraphId, TileKey};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn header_only_tile(end_offset: u32) -> Vec<u8> {
    let mut header = GraphTileHeader::default();
    header.set_end_offset(end_offset);
    bytemuck::bytes_of(&header).to_vec()
}

/// `GraphTile::CacheTileURL("http://.../{tilePath}", id, getter, tile_dir)` with a getter that
/// answers every request with `body`: whether a tile came back.
async fn cache_tile_url(
    body: Vec<u8>,
    gzipped: bool,
    id: GraphId,
    tile_dir: &std::path::Path,
) -> bool {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
        .mount(&server)
        .await;
    let src = HttpSource::connect(HttpSourceOptions {
        tile_url: format!("{}/{{tilePath}}", server.uri()),
        gzipped,
        tile_dir: Some(tile_dir.to_path_buf()),
        verify_build_id: false,
        ..HttpSourceOptions::default()
    })
    .await
    .unwrap();
    matches!(src.get(TileKey::Graph(id)).await, Ok(Some(_)))
}

fn cached_entries(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "id.txt")
        .collect()
}

#[tokio::test]
async fn graph_tile_integrity_download_that_is_not_a_tile_is_not_cached() {
    let html = b"<html>sign in</html>".to_vec();
    let header_size = u32::try_from(std::mem::size_of::<GraphTileHeader>()).unwrap();
    let bodies = [
        ("html", html.clone(), false),
        ("truncated tile", header_only_tile(header_size + 1), false),
        ("empty", Vec::new(), false),
        ("html as gzip", html, true),
    ];
    for (name, body, gzipped) in bodies {
        let tmp = tempfile::tempdir().unwrap();
        let tile_dir = tmp.path().join("cache_tile_url");
        assert!(
            !cache_tile_url(body, gzipped, GraphId::new(746, 2, 0), &tile_dir).await,
            "{name}"
        );
        // connecting the source (the reader's job in C++) writes `id.txt`; nothing else may be
        // cached
        assert_eq!(cached_entries(&tile_dir), Vec::<String>::new(), "{name}");
    }
}

#[tokio::test]
async fn graph_tile_integrity_downloaded_tile_is_cached() {
    let tmp = tempfile::tempdir().unwrap();
    let tile_dir = tmp.path().join("cache_tile_url");
    let header_size = u32::try_from(std::mem::size_of::<GraphTileHeader>()).unwrap();
    let tile_id = GraphId::new(746, 2, 0);
    assert!(cache_tile_url(header_only_tile(header_size), false, tile_id, &tile_dir).await);
    assert!(
        tile_dir
            .join(GraphTile::file_suffix(tile_id, SUFFIX_NON_COMPRESSED, None).unwrap())
            .exists()
    );
}
