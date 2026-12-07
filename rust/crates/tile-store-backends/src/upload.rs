//! `valhalla_upload_tiles`: multipart upload of a tile tar to `<prefix>/<build_id>/tiles.tar`,
//! then `<prefix>/latest.json` written last so readers never see a pointer to a partial object.

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use object_store::path::Path as ObjPath;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload, WriteMultipart};

use crate::provisional::{StoreError, TileSource};
use crate::tar::TarSource;

/// Multipart chunk size (S3 requires >= 5 MiB for all parts but the last).
pub const CHUNK_SIZE: usize = 16 << 20;
const MAX_IN_FLIGHT: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadResult {
    pub build_id: u16,
    pub key: String,
    pub size: u64,
    pub etag: Option<String>,
    pub latest_key: String,
}

fn os(e: &object_store::Error) -> StoreError {
    StoreError::Config(format!("upload failed: {e}"))
}

fn join(prefix: &str, rest: &str) -> String {
    let p = prefix.trim_matches('/');
    if p.is_empty() {
        rest.to_string()
    } else {
        format!("{p}/{rest}")
    }
}

/// Uploads `tar_path`. The build id is read from the tar's tiles (`set_tileset_build_id` makes it
/// identical across the tileset).
///
/// # Errors
/// Unreadable tar, tar without tiles, or object store failures (the multipart upload is aborted).
pub async fn upload_tileset(
    store: Arc<dyn ObjectStore>,
    prefix: &str,
    tar_path: &Path,
) -> Result<UploadResult, StoreError> {
    let tar = TarSource::open(tar_path, None, false)?
        .ok_or_else(|| StoreError::Config(format!("{} contains no tiles", tar_path.display())))?;
    let build_id = tar.tileset_id().unwrap_or(0);
    drop(tar);

    let key = join(prefix, &format!("{build_id}/tiles.tar"));
    let loc = ObjPath::from(key.as_str());
    let upload = store.put_multipart(&loc).await.map_err(|e| os(&e))?;
    let mut writer = WriteMultipart::new_with_chunk_size(upload, CHUNK_SIZE);
    let mut file = std::fs::File::open(tar_path)
        .map_err(|e| StoreError::io(tar_path.display().to_string(), e))?;
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut size = 0u64;
    loop {
        let n = match file.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                let _ = writer.abort().await;
                return Err(StoreError::io(tar_path.display().to_string(), e));
            }
        };
        if n == 0 {
            break;
        }
        size += n as u64;
        if let Err(e) = writer.wait_for_capacity(MAX_IN_FLIGHT).await {
            return Err(os(&e));
        }
        writer.write(&buf[..n]);
    }
    let put = writer.finish().await.map_err(|e| os(&e))?;

    let latest_key = join(prefix, "latest.json");
    let latest = serde_json::json!({
        "build_id": build_id,
        "key": key,
        "size": size,
        "etag": put.e_tag,
    });
    store
        .put(
            &ObjPath::from(latest_key.as_str()),
            PutPayload::from(latest.to_string().into_bytes()),
        )
        .await
        .map_err(|e| os(&e))?;
    Ok(UploadResult {
        build_id,
        key,
        size,
        etag: put.e_tag,
        latest_key,
    })
}

/// Reads `<prefix>/latest.json` and returns the tar key it points to.
///
/// # Errors
/// Missing or malformed pointer.
pub async fn latest_key(store: &dyn ObjectStore, prefix: &str) -> Result<String, StoreError> {
    let loc = ObjPath::from(join(prefix, "latest.json").as_str());
    let body = store
        .get(&loc)
        .await
        .map_err(|e| os(&e))?
        .bytes()
        .await
        .map_err(|e| os(&e))?;
    let v: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|e| StoreError::Config(format!("latest.json: {e}")))?;
    v.get("key")
        .and_then(|k| k.as_str())
        .map(str::to_string)
        .ok_or_else(|| StoreError::Config("latest.json has no key".into()))
}
