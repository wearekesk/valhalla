//! TLS setup: rustls with the pure-Rust `rustls-rustcrypto` provider (no ring / aws-lc-rs).
//! Certificate verification stays ON (unlike C++ curler, which disables it).

use std::sync::Once;

static INSTALL: Once = Once::new();

/// Installs `rustls-rustcrypto` as the process-wide rustls provider unless another provider
/// was installed first. reqwest (`rustls-no-provider`) and `object_store`'s reqwest connector both
/// pick it up from there.
pub fn ensure_crypto_provider() {
    INSTALL.call_once(|| {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = rustls::crypto::CryptoProvider::install_default(rustls_rustcrypto::provider());
        }
    });
}
