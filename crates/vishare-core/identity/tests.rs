//! Test identity + fingerprint (`docs/todos/phase-1-identity-tls.md` §3).

use super::*;
use rustls::pki_types::CertificateDer;

#[test]
fn fingerprint_is_sha256_of_der() {
    // Golden SHA-256("") — chứng minh dùng đúng thuật toán, không phải hash tự chế.
    let empty = CertificateDer::from(Vec::new());
    assert_eq!(
        hex(&fingerprint_of(&empty)),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn fingerprint_hex_roundtrips() {
    let identity = EphemeralIdentity::generate(None).unwrap();
    let bytes = fingerprint_from_hex(&identity.fingerprint_hex()).unwrap();
    assert_eq!(bytes, identity.fingerprint());
    assert_eq!(identity.fingerprint_hex().len(), 64);
}

#[test]
fn every_session_gets_a_new_identity() {
    let first = EphemeralIdentity::generate(None).unwrap();
    let second = EphemeralIdentity::generate(None).unwrap();
    assert_ne!(first.fingerprint(), second.fingerprint());
}

#[test]
fn debug_does_not_leak_key_or_cert() {
    let identity = EphemeralIdentity::generate(None).unwrap();
    let debug = format!("{identity:?}");
    assert!(debug.contains(&identity.fingerprint_hex()));
    assert!(!debug.contains(&hex(identity.cert_der().as_ref())));
    assert!(!debug.contains(&hex(&identity.key_pkcs8)));
}

#[test]
fn invalid_fingerprint_hex_is_rejected() {
    assert!(fingerprint_from_hex("abc").is_err());
    assert!(fingerprint_from_hex(&"z".repeat(64)).is_err());
}
