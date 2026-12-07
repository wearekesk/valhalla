//! Pure-Rust (`RustCrypto`) `object_store::client::CryptoProvider`: SHA-256, HMAC-SHA256 (`SigV4`,
//! Azure shared key) and RS256 (GCS service accounts). Replaces `object_store`'s aws-lc-rs/ring
//! providers so the build stays free of C code.

use hmac::{Hmac, Mac};
use object_store::client::{CryptoProvider, DigestAlgorithm, DigestContext, HmacContext, Signer, SigningAlgorithm};
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::signature::{SignatureEncoding, Signer as _};
use sha2::{Digest, Sha256};

#[derive(Debug, Default, Clone, Copy)]
pub struct RustCryptoProvider;

fn generic(msg: impl Into<String>) -> object_store::Error {
    object_store::Error::Generic { store: "RustCryptoProvider", source: msg.into().into() }
}

struct ShaCtx {
    h: Option<Sha256>,
    out: Vec<u8>,
}

impl DigestContext for ShaCtx {
    fn update(&mut self, data: &[u8]) {
        if let Some(h) = self.h.as_mut() {
            h.update(data);
        }
    }

    fn finish(&mut self) -> object_store::Result<&[u8]> {
        let h = self.h.take().ok_or_else(|| generic("digest finished twice"))?;
        self.out = h.finalize().to_vec();
        Ok(&self.out)
    }
}

struct HmacCtx {
    m: Option<Hmac<Sha256>>,
    out: Vec<u8>,
}

impl HmacContext for HmacCtx {
    fn update(&mut self, data: &[u8]) {
        if let Some(m) = self.m.as_mut() {
            m.update(data);
        }
    }

    fn finish(&mut self) -> object_store::Result<&[u8]> {
        let m = self.m.take().ok_or_else(|| generic("hmac finished twice"))?;
        self.out = m.finalize().into_bytes().to_vec();
        Ok(&self.out)
    }
}

struct Rs256(rsa::pkcs1v15::SigningKey<Sha256>);

impl Signer for Rs256 {
    fn sign(&self, string_to_sign: &[u8]) -> object_store::Result<Vec<u8>> {
        let sig = self.0.try_sign(string_to_sign).map_err(|e| generic(format!("RS256 signing failed: {e}")))?;
        Ok(sig.to_vec())
    }
}

impl CryptoProvider for RustCryptoProvider {
    fn digest(&self, algorithm: DigestAlgorithm) -> object_store::Result<Box<dyn DigestContext>> {
        match algorithm {
            DigestAlgorithm::Sha256 => Ok(Box::new(ShaCtx { h: Some(Sha256::new()), out: Vec::new() })),
            other => Err(generic(format!("unsupported digest {other:?}"))),
        }
    }

    fn hmac(&self, algorithm: DigestAlgorithm, secret: &[u8]) -> object_store::Result<Box<dyn HmacContext>> {
        match algorithm {
            DigestAlgorithm::Sha256 => {
                let m = Hmac::<Sha256>::new_from_slice(secret).map_err(|e| generic(e.to_string()))?;
                Ok(Box::new(HmacCtx { m: Some(m), out: Vec::new() }))
            }
            other => Err(generic(format!("unsupported hmac {other:?}"))),
        }
    }

    fn sign(&self, algorithm: SigningAlgorithm, pem: &[u8]) -> object_store::Result<Box<dyn Signer>> {
        match algorithm {
            SigningAlgorithm::RS256 => {
                let text = std::str::from_utf8(pem).map_err(|e| generic(e.to_string()))?;
                let key = rsa::RsaPrivateKey::from_pkcs8_pem(text)
                    .or_else(|_| rsa::RsaPrivateKey::from_pkcs1_pem(text))
                    .map_err(|e| generic(format!("No RSA key found in pem file: {e}")))?;
                Ok(Box::new(Rs256(rsa::pkcs1v15::SigningKey::<Sha256>::new(key))))
            }
            other => Err(generic(format!("unsupported signing algorithm {other:?}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        use std::fmt::Write;
        b.iter().fold(String::new(), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        })
    }

    #[test]
    fn sha256_and_hmac_known_answers() {
        let p = RustCryptoProvider;
        let mut d = p.digest(DigestAlgorithm::Sha256).unwrap();
        d.update(b"abc");
        assert_eq!(hex(d.finish().unwrap()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        // RFC 4231 test case 2
        let mut h = p.hmac(DigestAlgorithm::Sha256, b"Jefe").unwrap();
        h.update(b"what do ya want for nothing?");
        assert_eq!(hex(h.finish().unwrap()), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        assert!(p.sign(SigningAlgorithm::RS256, b"not a pem").is_err());
    }
}
