//! Port of `valhalla/filesystem_utils.h`.

use std::path::{Path, PathBuf};

/// `has_data`: a contiguous container exposing its elements as a slice.
pub trait HasData {
    type Elem;
    fn data(&self) -> &[Self::Elem];
}

impl<T, const N: usize> HasData for [T; N] {
    type Elem = T;
    fn data(&self) -> &[T] {
        self
    }
}

impl<T> HasData for Vec<T> {
    type Elem = T;
    fn data(&self) -> &[T] {
        self
    }
}

impl<T> HasData for [T] {
    type Elem = T;
    fn data(&self) -> &[T] {
        self
    }
}

impl HasData for String {
    type Elem = u8;
    fn data(&self) -> &[u8] {
        self.as_bytes()
    }
}

impl HasData for str {
    type Elem = u8;
    fn data(&self) -> &[u8] {
        self.as_bytes()
    }
}

/// `save`: writes `data` to `fpath` through a temporary sibling and a rename, creating the
/// directory when needed and replacing an existing file. Returns whether it succeeded.
pub fn save<C: HasData<Elem = u8> + ?Sized>(fpath: &Path, data: &C) -> bool {
    if fpath.as_os_str().is_empty() {
        return false;
    }
    let Some(dir) = fpath.parent() else {
        return false;
    };
    if (!dir.exists() && std::fs::create_dir_all(dir).is_err()) || !dir.is_dir() {
        return false;
    }

    let mut tmp = PathBuf::new();
    while tmp.as_os_str().is_empty() || tmp.exists() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut candidate = fpath.as_os_str().to_owned();
        candidate.push(format!(".tmp_{:?}_{nanos}", std::thread::current().id()));
        tmp = PathBuf::from(candidate);
    }
    if std::fs::write(&tmp, data.data()).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    if std::fs::rename(&tmp, fpath).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}
