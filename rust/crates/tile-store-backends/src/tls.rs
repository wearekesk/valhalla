//! TLS setup: rustls with the `ring` crypto provider (never aws-lc-rs / openssl).
//! Certificate verification stays ON (unlike C++ curler, which disables it).

use std::sync::Once;

static INSTALL: Once = Once::new();

/// Installs rustls' `ring` provider as the process-wide rustls provider unless another provider
/// was installed first. reqwest (`rustls-no-provider`) and `object_store`'s reqwest connector both
/// pick it up from there.
pub fn ensure_crypto_provider() {
    INSTALL.call_once(|| {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            // ring lacks post-quantum key exchange; it is still the one C crypto dep we allow
            #[allow(deprecated)]
            let _ = rustls::crypto::CryptoProvider::install_default(
                rustls::crypto::ring::default_provider(),
            );
        }
    });
}
