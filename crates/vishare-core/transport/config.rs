//! Dựng cấu hình QUIC (server self-signed cert / client bỏ qua verify).

use std::sync::{Arc, OnceLock};

use quinn::TransportConfig;
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use super::error::TransportError;
use super::insecure::SkipServerVerification;
use super::pinned::FingerprintVerifier;
use crate::identity::EphemeralIdentity;

/// Tên server_name đưa vào `connect()` — verifier quyết định kiểm gì, không kiểm tên.
pub const SERVER_NAME: &str = "vishare";

/// ALPN bắt buộc cho QUIC (RFC 9001 §8.1).
pub const ALPN: &[u8] = b"vishare/1";

/// Subject alternative name của cert self-signed PoC.
const CERT_SUBJECT_ALT_NAME: &str = "vishare.local";

/// Provider crypto dùng `ring` (đúng quyết định `docs/dependencies.md` §rustls).
pub fn crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    static PROVIDER: OnceLock<Arc<rustls::crypto::CryptoProvider>> = OnceLock::new();
    PROVIDER
        .get_or_init(|| Arc::new(rustls::crypto::ring::default_provider()))
        .clone()
}

fn install_crypto_provider() {
    static INSTALL: OnceLock<()> = OnceLock::new();
    INSTALL.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Sinh cert ECDSA P-256 self-signed ephemeral (rcgen).
pub fn self_signed_cert()
-> Result<(CertificateDer<'static>, PrivateKeyDer<'static>), TransportError> {
    let certified = rcgen::generate_simple_self_signed(vec![CERT_SUBJECT_ALT_NAME.to_owned()])
        .map_err(|err| TransportError::Certificate(err.to_string()))?;
    let certificate = certified.cert.der().clone();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        certified.signing_key.serialize_der(),
    ));
    Ok((certificate, key))
}

/// Giữ QUIC sống khi màn hình tắt / P2P idle (AOSP shutdown ~150s — `docs/todos/p4-survival.md`).
const KEEP_ALIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

fn transport_config() -> Arc<TransportConfig> {
    let mut config = TransportConfig::default();
    config.keep_alive_interval(Some(KEEP_ALIVE_INTERVAL));
    Arc::new(config)
}

/// Server config với 1 cert self-signed, không yêu cầu client cert.
pub fn server_config() -> Result<quinn::ServerConfig, TransportError> {
    install_crypto_provider();
    let (certificate, key) = self_signed_cert()?;
    let mut config = quinn::ServerConfig::with_single_cert(vec![certificate], key)
        .map_err(|err| TransportError::Tls(err.to_string()))?;
    config.transport_config(transport_config());
    Ok(config)
}

/// Client config bỏ qua verify cert (xem `insecure.rs`).
pub fn client_config() -> Result<quinn::ClientConfig, TransportError> {
    install_crypto_provider();
    let verifier = SkipServerVerification::new(crypto_provider());
    let tls = rustls::ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|err| TransportError::Tls(err.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    let crypto =
        QuicClientConfig::try_from(tls).map_err(|err| TransportError::Tls(err.to_string()))?;
    let mut config = quinn::ClientConfig::new(Arc::new(crypto));
    config.transport_config(transport_config());
    Ok(config)
}

/// Server config từ identity ephemeral của session (cert riêng, ALPN `vishare/1`).
pub fn server_config_for(
    identity: &EphemeralIdentity,
) -> Result<quinn::ServerConfig, TransportError> {
    install_crypto_provider();
    let mut tls = rustls::ServerConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|err| TransportError::Tls(err.to_string()))?
        .with_no_client_auth()
        .with_single_cert(vec![identity.cert_der().clone()], identity.private_key())
        .map_err(|err| TransportError::Tls(err.to_string()))?;
    tls.alpn_protocols = vec![ALPN.to_vec()];

    let crypto =
        QuicServerConfig::try_from(tls).map_err(|err| TransportError::Tls(err.to_string()))?;
    let mut config = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    config.transport_config(transport_config());
    Ok(config)
}

/// Client config ghim fingerprint cert của A; resumption và 0-RTT tắt.
pub fn client_config_pinned(fingerprint: [u8; 32]) -> Result<quinn::ClientConfig, TransportError> {
    install_crypto_provider();
    let verifier = FingerprintVerifier::new(fingerprint, crypto_provider());
    let mut tls = rustls::ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|err| TransportError::Tls(err.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    tls.resumption = rustls::client::Resumption::disabled();
    tls.enable_early_data = false;

    let crypto =
        QuicClientConfig::try_from(tls).map_err(|err| TransportError::Tls(err.to_string()))?;
    let mut config = quinn::ClientConfig::new(Arc::new(crypto));
    config.transport_config(transport_config());
    Ok(config)
}
