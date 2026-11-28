//! Client verifier ghim SHA-256(cert DER) lấy từ QR (`docs/pairing-protocol.md` §3.1).

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, Error as TlsError, SignatureScheme};

use crate::identity;

/// Chấp nhận đúng một certificate theo fingerprint, từ chối mọi cert khác.
#[derive(Debug)]
pub struct FingerprintVerifier {
    pinned: [u8; 32],
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl FingerprintVerifier {
    pub fn new(pinned: [u8; 32], provider: Arc<rustls::crypto::CryptoProvider>) -> Self {
        Self { pinned, provider }
    }
}

impl ServerCertVerifier for FingerprintVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        if identity::fingerprint_of(end_entity) == self.pinned {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(TlsError::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::identity::EphemeralIdentity;
    use crate::transport::config::crypto_provider;

    #[test]
    fn accepts_matching_fingerprint_and_rejects_other() {
        let identity = EphemeralIdentity::generate(None).unwrap();
        let name = ServerName::try_from("vishare").unwrap();
        let now = UnixTime::since_unix_epoch(Duration::ZERO);

        let pinned = FingerprintVerifier::new(identity.fingerprint(), crypto_provider());
        assert!(
            pinned
                .verify_server_cert(identity.cert_der(), &[], &name, &[], now)
                .is_ok()
        );

        let wrong = FingerprintVerifier::new([0u8; 32], crypto_provider());
        assert!(
            wrong
                .verify_server_cert(identity.cert_der(), &[], &name, &[], now)
                .is_err()
        );
    }
}
