//! Tileset identity: `id.txt` (`load_id_txt_checksum` / `CacheTileURL::check_tile_checksum`) and
//! the build id every downloaded tile must carry.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tracing::{error, warn};

use crate::header;
use crate::provisional::StoreError;

/// `<tile_dir>/id.txt`: line 1 is the tile URL, line 2 the tileset build id once known.
#[derive(Debug, Clone)]
pub struct IdTxt {
    path: PathBuf,
    url: String,
}

impl IdTxt {
    /// Reads (or creates) `id.txt`. Returns the stored build id, if any.
    ///
    /// # Errors
    /// A first line that is missing or names a different URL (C++ throws the same messages), or
    /// a second line that is not a number.
    pub fn open(tile_dir: &Path, url: &str) -> Result<(Self, Option<u64>), StoreError> {
        let path = tile_dir.join("id.txt");
        let me = Self {
            path: path.clone(),
            url: url.to_string(),
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let mut lines = text.lines();
                let Some(first) = lines.next() else {
                    return Err(StoreError::Config(format!(
                        "Couldn't find a valid HTTP URL on the first line in {}",
                        path.display()
                    )));
                };
                if first != url {
                    return Err(StoreError::Config(
                        "Tile URL changed, configure a different mjolnir.tile_dir".into(),
                    ));
                }
                match lines.next().map(str::trim).filter(|l| !l.is_empty()) {
                    None => Ok((me, None)),
                    Some(l) => {
                        let id = l.parse::<u64>().map_err(|_| {
                            StoreError::Config(format!(
                                "invalid build id '{l}' in {}",
                                path.display()
                            ))
                        })?;
                        Ok((me, Some(id)))
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir_all(tile_dir)
                    .map_err(|e| StoreError::io(tile_dir.display().to_string(), e))?;
                std::fs::write(&path, format!("{url}\n"))
                    .map_err(|e| StoreError::io(path.display().to_string(), e))?;
                Ok((me, None))
            }
            Err(e) => Err(StoreError::io(path.display().to_string(), e)),
        }
    }

    fn record(&self, build_id: u64) {
        let res = std::fs::File::create(&self.path)
            .and_then(|mut f| write!(f, "{}\n{build_id}\n", self.url));
        if let Err(e) = res {
            warn!("failed to write {}: {e}", self.path.display());
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Checks each downloaded tile's build id against the tileset's. The expected id comes from
/// `id.txt`, the remote index probe, or the first tile (then persisted to `id.txt`). Unlike C++
/// (whose id.txt checksum is const), the first observed id is kept in memory, and the check runs
/// even without a `tile_dir`.
#[derive(Debug, Default)]
pub struct TilesetGuard {
    expected: Mutex<Option<u64>>,
    id_txt: Option<IdTxt>,
    id_txt_complete: std::sync::atomic::AtomicBool,
    enabled: bool,
}

impl TilesetGuard {
    #[must_use]
    pub fn new(id_txt: Option<IdTxt>, expected: Option<u64>, enabled: bool) -> Self {
        Self {
            expected: Mutex::new(expected),
            id_txt,
            id_txt_complete: std::sync::atomic::AtomicBool::new(expected.is_some()),
            enabled,
        }
    }

    #[must_use]
    pub fn expected(&self) -> Option<u64> {
        *self
            .expected
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Sets the expected id if none is known yet (e.g. from the index probe).
    pub fn learn(&self, build_id: u16) {
        let mut g = self
            .expected
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if g.is_none() {
            *g = Some(u64::from(build_id));
        }
    }

    /// `check_tile_checksum`.
    ///
    /// # Errors
    /// `TilesetChanged` (446) on a build id mismatch.
    pub fn check(&self, tile: &[u8]) -> Result<(), StoreError> {
        let build_id = header::build_id(tile).unwrap_or(0);
        if build_id == 0 && header::tile_checksum(tile).unwrap_or(0) == 0 {
            warn!(
                "Remote tile is missing the checksum attribute, please update the tile building valhalla instance"
            );
        }
        let mut g = self
            .expected
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match *g {
            None => {
                *g = Some(u64::from(build_id));
                self.record_once(build_id);
                Ok(())
            }
            Some(want) if self.enabled && want != u64::from(build_id) => {
                error!("Remote tar file has changed, remove the tile_dir and restart.");
                Err(StoreError::TilesetChanged)
            }
            Some(_) => {
                // id.txt may still lack line 2 when the expected id came from the index probe
                self.record_once(build_id);
                Ok(())
            }
        }
    }

    fn record_once(&self, build_id: u16) {
        use std::sync::atomic::Ordering;
        if let Some(t) = &self.id_txt
            && !self.id_txt_complete.swap(true, Ordering::AcqRel)
        {
            t.record(u64::from(build_id));
        }
    }

    /// The tileset build id when known and representable.
    #[must_use]
    pub fn tileset_id(&self) -> Option<u16> {
        self.expected().and_then(|v| u16::try_from(v).ok())
    }
}
