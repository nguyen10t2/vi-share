//! Ephemeral identity: key P-256 + cert self-signed, fingerprint SHA-256.
//!
//! Key/cert chỉ sống trong RAM theo session, không ghi disk, không in ra log
//! (`docs/pairing-protocol.md` §2.5, `docs/security.md` T8).

mod error;

pub use error::IdentityError;

use std::fmt;
use std::net::IpAddr;

use rcgen::{CertificateParams, KeyPair, SanType};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use time::{Duration, OffsetDateTime};

/// Hạn cert 24h — chỉ defense-in-depth; verifier **không** kiểm thời hạn.
pub const CERT_VALIDITY: Duration = Duration::hours(24);

/// Identity ephemeral của một pairing session.
pub struct EphemeralIdentity {
    cert_der: CertificateDer<'static>,
    key_pkcs8: Vec<u8>,
    fingerprint: [u8; 32],
}

impl EphemeralIdentity {
    /// Sinh key P-256 + cert self-signed mới. `san` chỉ để debug (verifier bỏ qua tên).
    pub fn generate(san: Option<IpAddr>) -> Result<Self, IdentityError> {
        let key = KeyPair::generate().map_err(|err| IdentityError::Generate(err.to_string()))?;

        let mut params = CertificateParams::default();
        if let Some(ip) = san {
            params.subject_alt_names = vec![SanType::IpAddress(ip)];
        }
        let now = OffsetDateTime::now_utc();
        params.not_before = now;
        params.not_after = now + CERT_VALIDITY;

        let cert = params
            .self_signed(&key)
            .map_err(|err| IdentityError::Generate(err.to_string()))?;
        let cert_der = cert.der().clone();
        let fingerprint = fingerprint_of(&cert_der);

        Ok(Self {
            cert_der,
            key_pkcs8: key.serialize_der(),
            fingerprint,
        })
    }

    pub fn cert_der(&self) -> &CertificateDer<'static> {
        &self.cert_der
    }

    /// PKCS#8 DER — tạo `PrivateKeyDer` mới mỗi lần gọi để không phải clone key.
    pub fn private_key(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_pkcs8.clone()))
    }

    pub fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }

    /// Hex lowercase 64 ký tự — dùng trong QR và UI.
    pub fn fingerprint_hex(&self) -> String {
        hex(&self.fingerprint)
    }
}

impl fmt::Debug for EphemeralIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Không in key/DER.
        f.debug_struct("EphemeralIdentity")
            .field("fingerprint", &hex(&self.fingerprint))
            .finish_non_exhaustive()
    }
}

/// SHA-256(cert DER) — `ring` đã có sẵn trong cây dependency qua rustls.
pub fn fingerprint_of(der: &CertificateDer<'_>) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, der.as_ref());
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_ref());
    out
}

pub fn fingerprint_from_hex(value: &str) -> Result<[u8; 32], IdentityError> {
    if value.len() != 64 {
        return Err(IdentityError::InvalidFingerprintLength(value.len()));
    }
    if !value.is_ascii() {
        return Err(IdentityError::InvalidFingerprintHex(value.to_owned()));
    }
    let mut out = [0u8; 32];
    for index in 0..32 {
        let pair = &value[index * 2..index * 2 + 2];
        out[index] = u8::from_str_radix(pair, 16)
            .map_err(|_| IdentityError::InvalidFingerprintHex(value.to_owned()))?;
    }
    Ok(out)
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests;

