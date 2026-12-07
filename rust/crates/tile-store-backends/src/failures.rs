//! `GraphReader::failed_downloads_` keyed by HTTP status, with `ClearRetryableFailures`.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::provisional::GraphId;

/// The codes curl `--retry` retries, plus 0 for no response (`is_retryable` in graphreader.cc).
#[must_use]
pub fn is_retryable(code: u16) -> bool {
    matches!(code, 0 | 408 | 429 | 500 | 502 | 503 | 504)
}

/// Tiles whose download failed, by HTTP status (0 = transport error).
#[derive(Debug, Default)]
pub struct FailedDownloads {
    inner: Mutex<HashMap<GraphId, u16>>,
}

impl FailedDownloads {
    #[must_use]
    pub fn get(&self, id: GraphId) -> Option<u16> {
        self.lock().get(&id).copied()
    }

    pub fn record(&self, id: GraphId, code: u16) {
        self.lock().insert(id, code);
    }

    /// Forgets transient failures (0/408/429/5xx); called between requests.
    pub fn clear_retryable(&self) {
        self.lock().retain(|_, c| !is_retryable(*c));
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    #[must_use]
    pub fn snapshot(&self) -> HashMap<GraphId, u16> {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<GraphId, u16>> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_retryable_keeps_permanent_failures() {
        let f = FailedDownloads::default();
        for (i, code) in [0u16, 404, 408, 429, 500, 501, 502, 503, 504, 401]
            .into_iter()
            .enumerate()
        {
            f.record(GraphId::new(u32::try_from(i).unwrap(), 2, 0), code);
        }
        f.clear_retryable();
        let mut left: Vec<u16> = f.snapshot().into_values().collect();
        left.sort_unstable();
        assert_eq!(left, vec![401, 404, 501]);
    }
}
