# Temporary Pairing Protocol — ViShare

> Trạng thái: thiết kế pairing ban đầu; core đã triển khai QR, pin, exporter và state machine. FFI Android hiện tự gọi confirm ở cả hai phía, UI chỉ hiển thị SAS và không chặn để người dùng xác nhận. Vì vậy các bước xác nhận thủ công và bảo đảm dựa trên chúng bên dưới là **mục tiêu thiết kế**, không phải bảo đảm của ứng dụng hiện tại; xem `security.md` §6 và `todos/phase-4-android-integration.md`.
> Ngày: 2026-11-21. Mọi API trong tài liệu đã kiểm tra trên docs.rs của đúng phiên bản phát hành (quinn 0.11.12, rustls 0.23, rcgen 0.14).
> Quy ước: **[Fact]** đã kiểm chứng nguồn chính thức · **[Assumption]** suy luận hợp lý · **[Recommendation]** đề xuất thiết kế.

---

## 1. Tổng quan

Mục tiêu: hai thiết bị Android xác định đúng nhau **trước khi** truyền file, không tài khoản, không trusted device lâu dài, không PKI riêng, không giao thức crypto tự chế.

Ba lớp bảo vệ, mỗi lớp làm một việc:

| Lớp | Cơ chế | Chống gì | Tự động hay thủ công |
|---|---|---|---|
| Mã hóa + toàn vẹn kênh | TLS 1.3 trong QUIC | Nghe lén, sửa đổi dữ liệu | Tự động (TLS) |
| Xác thực peer (máy) | Fingerprint certificate ghim từ QR | MITM giả mạo certificate | Tự động (code so khớp) |
| Xác nhận peer (người) | SAS từ TLS Exporter, người dùng so sánh | Peer trái phép (kể cả khi QR bị lộ) | Thủ công (người so sánh) |

**[Fact]** TLS 1.3 đã cung cấp mã hóa, toàn vẹn và (qua certificate) xác thực — ViShare **không** triển khai E2EE application-layer. **[Recommendation]** Toàn bộ phần "crypto" còn lại là: sinh key/cert bằng rcgen, so fingerprint SHA-256, và hash giá trị exporter để hiển thị SAS. Không có thuật toán tự thiết kế.

### Vai trò thiết bị

- **Device A (Host):** tạo pairing session, sinh ephemeral identity, chạy QUIC **server**, hiển thị QR.
- **Device B (Client):** quét QR, chạy QUIC **client**, ghim fingerprint từ QR.

A đồng thời là Wi-Fi Direct Group Owner và gọi `createGroup()`. Địa chỉ kết nối phải được xác định lúc chạy, không mặc định `192.168.49.1`; lưu ý địa chỉ GO trên chính máy GO có thể bị ẩn danh. Xem `docs/android-networking.md` và `docs/research/p2p-private-lan.md` §5.1.

---

## 2. TLS Certificate Specification

### 2.1 Thuật toán

**[Recommendation] ECDSA P-256 (PKCS_ECDSA_P256_SHA256).**

- **[Fact]** `rcgen::KeyPair::generate()` mặc định sinh đúng P-256/SHA-256; rustls/ring hỗ trợ đầy đủ.
- So với RSA: nhanh hơn, key nhỏ hơn, không có lợi ích nào của RSA trong mô hình self-signed ephemeral.
- So với Ed25519: cả hai đều đủ an toàn cho use case; P-256 được chọn vì là mặc định của rcgen và phổ biến tối đa trong TLS stack — không có lợi ích thực tế nào của Ed25519 bù được tính "mặc định, ít bất ngờ".
- **[Fact]** Key sống trong RAM Android (Rust heap). Không dùng Android Keystore (xem §2.4).

### 2.2 Certificate

**[Fact]** API rcgen 0.14 (lưu ý: blog cũ dùng `Certificate::from_params` + `serialize_der` — API ≤ 0.12, **không compile** trên 0.14):

```text
KeyPair::generate()                          -> key ECDSA P-256 (mặc định)
CertificateParams {
    not_before: now,
    not_after:  now + 24h,
    subject_alt_names: [SanType::IpAddress(A_ip)],
    ..Default::default()
}
params.self_signed(&key_pair)                -> Certificate
Certificate::der()                           -> CertificateDer (DER bytes)
KeyPair::serialize_der()                     -> PKCS#8 DER (chuyển thành PrivateKeyDer cho rustls)
```

Nội dung certificate:

| Trường | Giá trị | Ghi chú |
|---|---|---|
| Subject | để mặc định hoặc rỗng | Không có ý nghĩa trust |
| SAN | `SanType::IpAddress(ip của A trên interface p2p)` | Cho debug; verifier tùy chỉnh không kiểm tên |
| not_before / not_after | now / now + 24h | Xem §2.3 |
| Key usage | mặc định | |
| Signature | ECDSA-with-SHA256 | |

**[Fact]** rcgen **không có** API tính fingerprint — tự hash `cert.der()` bằng SHA-256.

```text
fingerprint = SHA-256(cert DER)        // 32 bytes
hiển thị    = hex hoặc Base32 (RFC 4648, không dấu phân cách gây nhầm)
```

**[Recommendation]** Trong Rust, thêm `sha2` **hoặc** để Kotlin tính fingerprint bằng `MessageDigest("SHA-256")` khi hiển thị (xem `docs/dependencies.md` §4 — mặc định: Kotlin tính khi cần, Rust chỉ cần so byte khi verify). Fingerprint trong QR: 32-byte hex (64 ký tự) là đủ, QR không thiếu chỗ.

### 2.3 Certificate expiration — có cần không?

**[Fact]** `CertificateParams::default()` đặt hạn 1975→4096; có thể đặt tự do (`rcgen::date_time_ymd`). Custom verifier nhận `now: UnixTime` nhưng **không bắt buộc** dùng.

**[Recommendation]** Đặt hạn 24h (gần bằng vòng đời session) như **defense-in-depth**, nhưng verifier **không kiểm thời hạn**. Lý do:

- Trust anchor duy nhất là fingerprint từ QR — QR là fresh, nên certificate cũ đến mấy cũng không giả mạo được.
- Kiểm thời hạn trên Android引入 vấn đề clock skew giữa hai máy, tạo lỗi pairing khó hiểu cho người dùng.
- Certificate sống đúng bằng session: hết session là hủy (§2.5). Hạn 24h chỉ là "chốt chặn" nếu code có bug quên hủy.

### 2.4 Android Keystore — có cần không?

**[Recommendation] Không.** Đánh giá:

| Tiêu chí | Android Keystore | RAM (Rust) |
|---|---|---|
| Chống trích xuất key | Tốt (không export được, có thể phần cứng) | Không (RAM đọc được nếu root) |
| Dùng được với rustls/ring | Khó — cần custom `SigningKey` provider plumbing, key "non-exportable" không nằm trong PKCS#8 | Trực tiếp |
| Phù hợp identity | Identity **ephemeral, sống theo session** | ✅ |

Key ephemeral sống vài phút và bị hủy cuối session — giá trị của phần cứng bảo vệ key là rất thấp, chi phí tích hợp lại cao. **[Assumption]** Threat "attacker đọc RAM của app" nằm ngoài phạm vi MVP (cần root/malware trên máy — lúc đó attacker đọc được cả file đang chia sẻ).

Giữ secret trong RAM Rust trên Android: không ghi disk, không log (kể cả `Debug`), hủy bằng drop khi session kết thúc. Zeroize triệt để là **không đảm bảo được** (compiler/CPU có thể copy) — chấp nhận, ghi nhận trong `docs/security.md`.

### 2.5 Vòng đời

```text
Sinh (rcgen, RAM) ──► Dùng (TLS config) ──► Session kết thúc/hết hạn/hủy
                                                     │
                                              Drop key + cert, đóng QUIC endpoint
                                              Không ghi disk ở bất kỳ đâu
```

Mỗi pairing session dùng **một** identity mới. Không tái sử dụng giữa các session (ngoài phạm vi: không có "trusted device" để tái sử dụng).

---

## 3. Certificate Validation & Pinning với Rustls

**[Fact]** Hai trait của rustls 0.23 (lưu ý API đổi so với ≤ 0.21 — `ClientConfig::dangerous().with_custom_certificate_verifier(...)` là **cũ**; 0.23: builder `ConfigBuilder::<ClientConfig, WantsVerifier>::dangerous().with_custom_certificate_verifier(...)`, hoặc post-build `ClientConfig::dangerous().set_certificate_verifier(...)`):

### 3.1 Bên B (client) — ghim fingerprint của A

Implement `rustls::client::danger::ServerCertVerifier`:

```text
verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
    -> so SHA-256(end_entity DER) với fingerprint từ QR
    -> khớp: Ok(ServerCertVerified::assertion())
    -> không khớp: Err(Error::InvalidCertificate(...))   // dừng handshake
verify_tls12_signature / verify_tls13_signature
    -> ủy quyền cho rustls::crypto::verify_tls1{2,3}_signature(..., &WebPkiSupportedAlgorithms)
supported_verify_schemes() -> provider.signature_verification_algorithms.supported_schemes()
```

**[Fact]** `ClientConfig::resumption` mặc định **bật**; 0-RTT mặc định **tắt**.

**[Recommendation] Tắt resumption** (`Resumption::disabled()`) cho pairing connection:

- Resumed session **không trao certificate** — breaks hoàn toàn trust model "ghim fingerprint".
- Exporter vẫn sinh SAS đồng thuận trên resumed session → SAS "khớp" mà không hề có bằng chứng identity mới.
- Chi phí: mỗi kết nối tốn 1 RTT — chấp nhận được cho chia sẻ file.

### 3.2 Bên A (server) — xác thực client?

Hai phương án:

| | (1) Server-auth only | (2) mTLS 2 chiều |
|---|---|---|
| Cấu hình | `with_no_client_auth()` | Custom `ClientCertVerifier` (cùng pattern với §3.1) |
| B xác thực A | Fingerprint từ QR (tự động) | Tương tự |
| A xác thực B | **SAS + người dùng xác nhận** | Fingerprint B hiển thị + SAS + người dùng |
| Chống peer trái phép khi QR lộ | ✅ (SAS không khớp vì attacker không có session thật với B... xem §6) | Tương tự — attacker vẫn sinh cert được |
| Phức tạp | Thấp | Thêm 1 cert sinh, 1 verifier, 1 bước hiển thị |

**[Recommendation] Phương án (1) cho MVP.** Lý do:

- Trong mô hình ephemeral, cert của B **không có giá trị identity** — attacker cũng sinh cert mới tự do. mTLS không tăng bảo mật đáng kể; bước quyết định vẫn là so SAS bằng mắt.
- **[Fact]** Với (1), A vẫn biết peer qua kênh đã mã hóa (HELLO mang tên thiết bị), và exporter của session đã bind vào handshake (key share của cả hai phía) — SAS chứng minh "A và B đang dùng chung đúng session này".
- (2) giữ làm **hardening tùy chọn** nếu sau này muốn identity B nằm trong TLS transcript (audit/forensic). Hạ tầng verifier viết cho (1) tái sử dụng được nguyên vẹn cho (2).

**[Fact]** `WebPkiClientVerifier`/`WebPkiServerVerifier` **không phù hợp** — đòi hỏi chain dẫn đến trust anchor; mô hình self-signed per-pair không có trust anchor.

### 3.3 Wiring vào Quinn

```text
rustls::ServerConfig::builder()...with_single_cert(vec![cert.der().clone()], key)  -> ServerConfig
quinn::ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(rustls_server_config)?))

rustls::ClientConfig (custom verifier) -> QuicClientConfig::try_from(...) -> quinn::ClientConfig::new(...)
```

**[Fact]** `QuicServerConfig`/`QuicClientConfig`: `TryFrom<rustls::...Config>`, error `NoInitialCipherSuite`; config phải bật TLS 1.3.

**[Fact — RFC 9001 §8.1]** QUIC **MUST** dùng ALPN; rustls mặc định không gửi ALPN. Bản hiện tại dùng `alpn_protocols = [b"vishare/2"]` cho **cả hai** config; bản `vishare/1` cũ không tương thích. Sai ALPN → QUIC đóng với `no_application_protocol` (0x0178).

**[Fact]** `endpoint.connect(addr, server_name)` vẫn cần `server_name` parse được (IP hoặc DNS name) — với custom verifier bỏ qua kiểm tên, truyền IP của A (hoặc hằng `"vishare"` dạng DNS) đều được; verifier quyết định kiểm gì.

**[Fact]** `Connection::peer_identity()` trả `Option<Box<dyn Any>>`, downcast về `Vec<CertificateDer>` — dùng để log/hiển thị fingerprint phía server nếu cần (phương án (2)).

---

## 4. QR Invitation

### 4.1 Tại sao cần QR? QR + SAS có thừa không?

**Đánh giá (câu hỏi hoàn thành #3):**

- **SAS alone** đủ về mặt cryptographic để phát hiện MITM (xem §6.1) — nhưng kiểm chứng **thủ công**. Người dùng lơ là → mất bảo vệ.
- **QR fingerprint alone** xác thực A→B **tự động**, nhưng không xác nhận được B với A, và không bảo vệ khi QR bị chụp lại/lan truyền.
- **Kết hợp cả hai** chi phí = 0 (QR đã phải chứa session token), và tách việc thành: máy kiểm certificate tự động, người xác nhận peer thủ công. Hai lớp độc lập, một lớp fail không sập cả hệ thống.

**[Recommendation] Giữ QR + SAS.** QR chứa fingerprint để pin **tự động**; SAS là bước xác nhận **hai chiều của người dùng**.

### 4.2 QR payload

**[Recommendation]** Định dạng URI, parse thủ công được ở cả Kotlin lẫn Rust **không cần dependency mới** (không dùng serde_json):

```text
vishare-pair.v1?sid=<b64url 16B>&nonce=<b64url 16B>&addr=<ip>&port=<udp port>&fp=<hex 32B>&exp=<unix seconds>[&ssid=<b64url>&pass=<b64url>][&band=2|5|6]
```

| Trường | Kiểu | Nguồn | Ý nghĩa |
|---|---|---|---|
| `sid` | 128-bit random | A sinh | Nhận diện pairing session (lookup, chống nhầm session) |
| `nonce` | 128-bit random | A sinh | B chứng minh "đã quét đúng QR"; ràng buộc kết nối với lời mời |
| `addr`, `port` | IP:port của A trên interface p2p | Android cung cấp | Điểm kết nối QUIC |
| `fp` | SHA-256(cert A, DER) | Tính từ cert | Ghim identity của A |
| `exp` | Unix time | A đặt (vd +120s) | Hạn dùng QR |

- **[Fact]** Dung lượng QR tối đa ~2953 byte (version 40) — payload trên < 200 byte, thoải mái.
- `ssid`/`pass` tùy chọn chứa credentials nhóm, `band` tùy chọn cho biết băng; mã mời là dữ liệu nhạy cảm. Lộ nonce/mã mời có thể cho attacker kết nối tới A; SAS hiện không chặn tự động (§6 `security.md`).
- **[Recommendation]** QR chỉ hiển thị trên màn hình A (không in, không lưu). Hết hạn thì QR cũ vô hiệu vì A đã đổi session.

---

## 5. SAS (Short Authentication String)

### 5.1 Sinh SAS — TLS Exporter

**[Fact]** `quinn::Connection::export_keying_material(output: &mut [u8], label: &[u8], context: &[u8]) -> Result<(), ExportKeyingMaterialError>` — "When both peers call this method with the same label and context arguments and output buffers of equal length, they will get the same sequence of bytes" (docs.rs/quinn 0.11.12; giao diện RFC 5705, bản chất RFC 8446 §7.5: `TLS-Exporter = HKDF-Expand-Label(exporter_master_secret, label, Hash(context), len)`).

**[Fact]** Giá trị exporter được **bind vào TLS session**: chứa `exporter_master_secret` sinh từ handshake (key share hai phía, transcript, Finished) — RFC 8446 §7.5. MITM không thể làm hai nửa session cho ra cùng exporter.

**[Recommendation] Cấu hình SAS:**

```text
label   = b"vishare sas v1"
context = sid (16B) || nonce (16B)         // ràng buộc SAS với pairing transcript
output  = 4 bytes
sas_num = u32::from_be_bytes(output) mod 10^8
hiển thị = "1234 5678"                     // 8 chữ số, 2 nhóm 4 — đọc qua điện thoại dễ
```

- **[Fact]** Exporter xuất hiện cả hai phía với cùng label/context/len ⇒ **hai máy tự ra cùng số** — không cần trao đổi thêm gì.
- Context chứa `sid||nonce` ⇒ SAS gắn với **đúng lời mời pairing** (không chỉ với TLS session nói chung): nếu kết nối lạc vào session khác, context khác → SAS khác.
- **[Recommendation]** Gọi exporter **ngay sau khi handshake hoàn tất** và trước mọi message ứng dụng; cache giá trị trong session.

### 5.2 Cường độ

- 8 chữ số ≈ 26 bit. **[Fact]** Xác suất MITM đoán đúng SAS ≈ 10⁻⁸ mỗi phiên (giả sử attacker có 1 lần thử và người dùng so sánh đúng). Với retry chủ động, an toàn thực tế tương đương ZRTP (SAS ngắn truyền thống).
- **[Recommendation]** Sau 3 lần SAS mismatch liên tiếp trong cùng session → hủy session, yêu cầu tạo lời mời mới (chống dò).

### 5.3 Quy trình xác nhận hai chiều

1. A hiển thị `1234 5678`; B hiển thị `1234 5678` (tính từ exporter của cùng session).
2. Hai người dùng so sánh với nhau (đọc qua điện thoại / nhìn màn hình đối phương).
3. **Cả hai** bấm "Khớp" → pairing hoàn tất → cho phép transfer.
4. Bất kỳ bên nào bấm "Không khớp" → hủy session ngay, xóa identity, không cho thử lại trên session cũ.

**[Fact]** Không có kênh out-of-band tự động nào giữa hai máy ngoài QR + giọng nói/mắt người — so sánh SAS là điểm trust cuối. Đây là giới hạn thiết kế có chủ đích (không tài khoản, không server).

> **Triển khai v0.1 (UX):** giao thức giữ nguyên `CONFIRM`, nhưng app **tự gửi CONFIRM
> ngay khi có SAS** (trong `Session::accept`/`Session::connect`) thay vì chờ người bấm.
> SAS vẫn hiện trên cả hai máy để đối chiếu; người dùng chỉ can thiệp khi thấy lệch
> (bấm **Kết thúc phiên**). Hệ quả bảo mật được ghi ở [`security.md`](security.md) §6 mục 1.
> Nếu cần quay lại mô hình chặn: bỏ lời gọi `confirm` tự động trong `accept`/`connect`
> và thêm lại nút Khớp — không phải đổi protocol hay format message.

### 5.4 Trạng thái chờ xác nhận

- Timeout SAS: **120 giây** kể từ khi handshake xong. Hết giờ → hủy session.
- Trong khi chờ SAS, **không** chấp nhận TRANSFER_* — control stream chỉ mở sau khi cả hai xác nhận.

---

## 6. Replay & MITM — cơ chế chống

### 6.1 MITM

| Bước tấn công | Phòng vệ |
|---|---|
| MITM giả cert của A | B so SHA-256(cert DER) với fingerprint trong QR → handshake fail (tự động) |
| MITM terminate TLS hai đầu (2 session) | Hai session có exporter **khác nhau** → SAS hai máy không khớp → người dùng hủy (§5) |
| MITM relay trong suốt | Không đọc/sửa được — TLS 1.3 (không có gì để "chống", đây là thắng của TLS) |
| MITM thay QR trên màn hình A | Kênh QR là quang học (màn hình A) — nằm ngoài threat model mạng. Xem `docs/security.md` |

**[Fact]** Hai kiểm chứng độc lập: fingerprint (máy, tự động) + SAS (người, thủ công). Attacker phải qua **cả hai**.

### 6.2 Replay

| Vector | Phòng vệ |
|---|---|
| Replay handshake TLS/QUIC | **[Fact]** TLS 1.3: key share ephemeral mỗi handshake; replay không ra được Finished hợp lệ → không có session |
| Replay message ứng dụng (đã bắt từ session cũ) | TLS 1.3 record layer: key/nonce riêng mỗi record; message cũ = AEAD fail (RFC 8446 §5.3) |
| Kết nối lại bằng QR cũ đã chụp | `exp` trong QR + A chỉ chấp nhận `sid` của session đang mở; `nonce` phải khớp. QR hết hạn/session đóng → fail. Nếu kịp trước khi hết hạn: vẫn phải qua SAS với người dùng thật → fail ở §5 |
| Session hijacking (kết nối vào session của người khác) | `sid` 128-bit ngẫu nhiên, không đoán được; chỉ 1 session pairing mở tại một thời điểm trên A (KISS) |
| Resumption/0-RTT replay | Tắt resumption (§3.1), 0-RTT mặc định tắt — **[Fact]** `enable_early_data` default `false`, `max_early_data_size` default `0` |

**[Recommendation]** `HELLO` (message đầu tiên sau handshake) bắt buộc mang `sid` + `nonce`; sai → đóng connection ngay (không retry). Đây là bước "kết nối vào đúng lời mời".

---

## 7. Luồng Pairing (Sequence)

```mermaid
sequenceDiagram
    autonumber
    participant U_A as User A
    participant A as Device A (Host, QUIC server)
    participant B as Device B (Client)
    participant U_B as User B

    Note over A: Tạo session: sinh sid, nonce,<br/>key P-256 + cert self-signed,<br/>QUIC endpoint (bind socket vào p2p network)
    A->>U_A: Hiển thị QR (sid, nonce, addr, fp, exp)
    U_A->>B: Cho B quét QR (quang học)
    Note over B: Verify fp chuẩn bị pin<br/>Tạo QUIC client (bind socket vào p2p network)
    B->>A: QUIC handshake (ClientHello)
    A->>B: Certificate (self-signed, ephemeral)
    Note over B: So SHA-256(cert) == fp từ QR<br/>sai → đóng, cảnh báo MITM
    B->>A: HELLO {sid, nonce, device_name}
    Note over A: Kiểm sid + nonce khớp session hiện tại<br/>sai → đóng connection
    A->>B: HELLO_ACK {device_name}
    Note over A,B: Cả hai tính SAS từ TLS exporter<br/>(label "vishare sas v1", context sid||nonce)
    A->>U_A: Hiển thị "1234 5678"
    B->>U_B: Hiển thị "1234 5678"
    U_A->>U_B: So sánh (đọc cho nhau / nhìn màn hình)
    U_A->>A: Xác nhận Khớp
    U_B->>B: Xác nhận Khớp
    B->>A: PAIR_CONFIRM
    A->>B: PAIR_CONFIRM
    Note over A,B: Paired — mở control stream, cho phép transfer
    A->>B: (transfer — xem docs/architecture.md)
    Note over A,B: Kết thúc: đóng connection, hủy key/cert,<br/>giải phóng session (không để lại identity)
```

**Timeout:** QR hết hạn 120s · handshake 30s (mặc định `max_idle_timeout` QUIC là 30s, **[Fact]** hiệu lực = min hai phía) · chờ SAS 120s · chờ PAIR_CONFIRM 30s.

---

## 8. State Machine

### 8.1 Device A (Host)

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> SessionCreated: create_session()<br/>sinh sid, nonce, identity, endpoint
    SessionCreated --> WaitingConnection: hiển thị QR
    WaitingConnection --> Handshaking: accept connection
    Handshaking --> WaitingConnection: HELLO sai sid/nonce (đóng conn)
    Handshaking --> SasPending: handshake OK + HELLO hợp lệ
    SasPending --> WaitingConnection: timeout 120s (giữ session, chờ kết nối khác)
    SasPending --> Paired: user xác nhận Khớp + PAIR_CONFIRM từ B
    SasPending --> Cancelled: user Không khớp / hủy
    Paired --> Transferring: TRANSFER_REQUEST
    Transferring --> Paired: transfer xong / cancel
    Paired --> Closed: user đóng / timeout idle
    Transferring --> Closed: user đóng / lỗi
    Cancelled --> Closed: hủy session
    WaitingConnection --> Closed: hết hạn session
    Closed --> [*]: drop identity, đóng endpoint
```

### 8.2 Device B (Client)

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> QrScanned: quét QR hợp lệ (còn hạn)
    QrScanned --> Connecting: connect(addr, server_name)
    Connecting --> Verifying: handshake hoàn tất
    Verifying --> QrScanned: fingerprint sai → cảnh báo MITM, bỏ QR
    Verifying --> SasPending: fingerprint OK + HELLO/HELLO_ACK
    SasPending --> Paired: user xác nhận Khớp + PAIR_CONFIRM từ A
    SasPending --> Cancelled: user Không khớp / timeout 120s
    Paired --> Transferring: gửi TRANSFER_REQUEST
    Transferring --> Paired: xong / cancel
    Paired --> Closed: đóng
    Cancelled --> Closed: hủy
    Closed --> [*]: giải phóng
```

**[Recommendation]** Một trạng thái terminal duy nhất `Closed` chịu trách nhiệm: đóng QUIC connection (`Connection::close`), drop identity, xóa cache SAS, giải phóng network. Không có "session lưu lại" — tái kết nối = tạo lời mời mới.

---

## 9. Error Handling

| Lỗi | Phát hiện | Hành động | Hiện UI |
|---|---|---|---|
| Fingerprint không khớp | B, lúc handshake (`ServerCertVerifier`) | Đóng connection ngay, **không** thử lại | "Không thể xác minh thiết bị — có thể đang bị nghe trộm" |
| HELLO sai `sid`/`nonce` | A, message đầu tiên | Đóng connection, giữ session (chờ kết nối đúng) | Im lặng (log nội bộ) |
| SAS không khớp | Người dùng | Hủy session phía không khớp | "Mã xác nhận không khớp — phiên đã bị hủy" |
| QR hết hạn | B, khi quét (`exp`) | Không kết nối | "Mã QR đã hết hạn — yêu cầu tạo lại" |
| Timeout chờ SAS | Cả hai | Hủy session (A) / hủy kết nối (B) | "Hết thời gian xác nhận" |
| Người dùng hủy | Cả hai | `Connection::close`, drop identity | Trạng thái Idle |
| Postcard decode lỗi (control stream) | Cả hai | Đóng connection (peer không tương thích/khác phiên bản) | "Phiên bản không tương thích" |
| ALPN không khớp | QUIC (`no_application_protocol`) | Connection fail | "Không thể kết nối" |
| Mất network / Wi-Fi Direct drop | QUIC idle timeout / OS callback | Đóng session, dừng transfer | "Mất kết nối" |

**Nguyên tắc:** lỗi liên quan đến **identity/fingerprint** → hủy cả session (không retry trên session cũ). Lỗi **kết nối** → có thể chờ kết nối mới trong hạn session. Decode lỗi → đóng connection (không đoán ý peer).

---

## 10. Trả lời các câu hỏi hoàn thành

1. **Hai thiết bị xác thực nhau bằng cơ chế nào?** B tự động ghim fingerprint SHA-256(cert A) từ QR. SAS từ TLS Exporter được hiển thị để người dùng đối chiếu, nhưng ứng dụng hiện tự xác nhận và không bắt buộc bấm Khớp; do đó không có bước xác thực B bằng người dùng mang tính bắt buộc.
2. **Certificate và private key tạo/dùng/hủy thế nào?** Sinh bằng `rcgen::KeyPair::generate()` + `CertificateParams::self_signed()` trong RAM, dùng để cấu hình rustls, hủy bằng drop khi session kết thúc/hết hạn — không qua disk, không log, không Keystore (§2.4–2.5).
3. **QR + SAS có cần kết hợp?** QR cung cấp pin tự động; SAS chỉ bổ sung xác nhận của người khi thực sự được đối chiếu. QR bị lộ có thể cho phép peer trái phép kết nối; tự xác nhận SAS không ngăn được điều đó (§4.1).
4. **Chống MITM và replay?** Fingerprint pin bảo vệ phía B theo giả định QR đáng tin; SAS bind vào TLS session nhưng không được bắt buộc kiểm tra (§6.1). Replay: TLS 1.3 bảo vệ record/handshake; lớp ứng dụng dùng `sid`+`nonce` trong HELLO và QR có hạn (§6.2).
5. **Bind QUIC UDP socket vào Wi-Fi Direct?** Xem `docs/android-networking.md`.
6. **Tích hợp Quinn ít phức tạp nhất?** Xem `docs/architecture.md` + `docs/dependencies.md`.
7. **Dependency tối thiểu?** Xem `docs/dependencies.md`.
8. **Phần nào cần PoC?** Xem `docs/implementation-plan.md`.

---

## 11. Giới hạn công bố

- **[Assumption]** Không bảo vệ được nếu attacker điều khiển được màn hình/QR quang học của A (ngoài threat model mạng).
- **[Assumption]** So sánh SAS bằng mắt/người dùng là mắt xích yếu nhất — thiết kế giảm thiểu bằng fingerprint pin tự động, nhưng không loại bỏ.
- Không có "revoke" cho identity ephemeral — không cần, vì identity không sống quá session.
- Không chống được attacker đã chiếm quyền điều khiển máy (root/malware) — mọi secret trong RAM đều bị lộ.

---

## Nguồn tham khảo

- [docs.rs/quinn 0.11.12 — Connection](https://docs.rs/quinn/0.11.12/quinn/struct.Connection.html) (`export_keying_material`, `peer_identity`)
- [docs.rs/rcgen 0.14](https://docs.rs/rcgen/0.14.0/rcgen/) (`KeyPair`, `CertificateParams`, `SanType`, `self_signed`) — đối chiếu API cũ: 0.12.1, 0.13.2
- [docs.rs/rustls 0.23 — client::danger::ServerCertVerifier](https://docs.rs/rustls/0.23.31/rustls/client/danger/trait.ServerCertVerifier.html), [server::danger::ClientCertVerifier](https://docs.rs/rustls/0.23.31/rustls/server/danger/trait.ClientCertVerifier.html), `ClientConfig::resumption`, `DangerousClientConfig::set_certificate_verifier`
- [RFC 8446 §7.5 — Exporters](https://www.rfc-editor.org/rfc/rfc8446.html#section-7.5) · [RFC 5705](https://www.rfc-editor.org/rfc/rfc5705) · [RFC 9001 §8.1 — ALPN](https://www.rfc-editor.org/rfc/rfc9001.html#section-8.1)
- [docs.rs/quinn-proto 0.11.18 — QuicServerConfig/QuicClientConfig](https://docs.rs/quinn-proto/0.11.18/quinn_proto/crypto/rustls/struct.QuicServerConfig.html)
