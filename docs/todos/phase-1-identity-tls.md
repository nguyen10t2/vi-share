# Phase 1 — Identity & TLS config (desktop)

> Todo chi tiết. Kế hoạch: [`../implementation-plan.md`](../implementation-plan.md) §2 Phase 1.
> Đặc tả: [`../pairing-protocol.md`](../pairing-protocol.md) §2–3. Mục tiêu: mọi thứ test được trên desktop, không cần thiết bị.

## 1. Module `identity` (vishare-core)

- [ ] `EphemeralIdentity::generate() -> Result<Self, IdentityError>`:
  - `KeyPair::generate()` (mặc định P-256/SHA-256 — **API rcgen 0.14**, không dùng `Certificate::from_params` của ≤ 0.12)
  - `CertificateParams`: `not_before = now`, `not_after = now + 24h`, `subject_alt_names = [SanType::IpAddress(ip)]`
  - `params.self_signed(&key_pair) -> Certificate`
  - Giữ `Certificate::der()` (DER) + `KeyPair::serialize_der()` (PKCS#8 → `PrivateKeyDer`) trong struct
- [ ] `fingerprint() -> [u8; 32]`: SHA-256 trên cert DER — dùng `ring::digest::digest(&ring::digest::SHA256, der)` (ring đã có trong dependency tree qua rustls — **không thêm sha2**, [`../dependencies.md`](../dependencies.md) §4)
- [ ] `fingerprint_display() -> String`: hex lowercase (cho QR + UI)
- [ ] Drop = hủy key: **không** `serialize_pem`, **không** ghi disk, **không** `Debug` in key/DER ([`../security.md`](../security.md) T8)
- [ ] Error enum + `thiserror`

## 2. TLS config

- [ ] **Server config:** `rustls::ServerConfig::builder().with_no_client_auth().with_single_cert(vec![cert.der().clone()], key)` → `QuicServerConfig::try_from(...)` → `quinn::ServerConfig::with_crypto(...)`
- [ ] **Client config với custom verifier:** implement `rustls::client::danger::ServerCertVerifier` ([`../pairing-protocol.md`](../pairing-protocol.md) §3.1):
  - `verify_server_cert`: so `fingerprint(end_entity)` với pinned fp → `Ok(ServerCertVerified::assertion())` / `Err(Error::InvalidCertificate(...))`
  - `verify_tls12_signature`/`verify_tls13_signature`: ủy quyền `rustls::crypto::verify_tls1{2,3}_signature(..., &WebPkiSupportedAlgorithms)`
  - `supported_verify_schemes()`: `provider.signature_verification_algorithms.supported_schemes()`
  - Builder 0.23: `ConfigBuilder::<ClientConfig, WantsVerifier>::dangerous().with_custom_certificate_verifier(...)` (API mới — không phải `ClientConfig::dangerous().with_custom_certificate_verifier`)
- [ ] `alpn_protocols = [b"vishare/1"]` cho **cả hai** config ([RFC 9001 §8.1](https://www.rfc-editor.org/rfc/rfc9001.html#section-8.1))
- [ ] Tắt resumption: `ClientConfig::resumption = Resumption::disabled()`; không bật `enable_early_data`
- [ ] Wiring quinn: `QuicClientConfig::try_from(client_config)` → `quinn::ClientConfig::new(...)`

## 3. Tests (bắt buộc — logic mới)

- [ ] Golden fingerprint: cert sinh với seed/fixture cố định → fingerprint khớp giá trị kỳ vọng
- [ ] Verifier **chấp nhận** cert đúng fingerprint (loopback handshake thành công)
- [ ] Verifier **từ chối** cert sai fingerprint → handshake fail với `InvalidCertificate`
- [ ] Mỗi session sinh identity mới → fingerprint khác nhau (không tái sử dụng)
- [ ] Resumption bị từ chối: thử reconnect với session state cũ → fail
- [ ] ALPN mismatch: client/server sai alpn → `no_application_protocol`
- [ ] Không secret trong log: test log output ở mức debug không chứa key/DER

## Done when

- [ ] `cargo test` xanh toàn bộ
- [ ] Handshake QUIC loopback với cert tự sinh + pin fingerprint hoạt động
- [ ] API rcgen 0.14 đúng (compile với `CertificateParams::self_signed` + `Certificate::der()`, không API cũ)
