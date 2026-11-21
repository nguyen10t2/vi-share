//! Dựng cấu hình QUIC (server self-signed cert / client bỏ qua verify).

use std::sync::{Arc, OnceLock};

use quinn::crypto::rustls::QuicClientConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use super::error::TransportError;
use super::insecure::SkipServerVerification;

/// Tên server_name đưa vào `connect()` — client PoC không verify nên giá trị chỉ để log.
pub const SERVER_NAME: &str = "vishare";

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

/// Server config với 1 cert self-signed, không yêu cầu client cert.
pub fn server_config() -> Result<quinn::ServerConfig, TransportError> {
    install_crypto_provider();
    let (certificate, key) = self_signed_cert()?;
    quinn::ServerConfig::with_single_cert(vec![certificate], key)
        .map_err(|err| TransportError::Tls(err.to_string()))
}

/// Client config bỏ qua verify cert (xem `insecure.rs`).
pub fn client_config() -> Result<quinn::ClientConfig, TransportError> {
    install_crypto_provider();
    let verifier = SkipServerVerification::new(crypto_provider());
    let mut tls = rustls::ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|err| TransportError::Tls(err.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    tls.enable_early_data = true;
    let crypto = QuicClientConfig::try_from(tls).map_err(|err| TransportError::Tls(err.to_string()))?;
    Ok(quinn::ClientConfig::new(Arc::new(crypto)))
}
