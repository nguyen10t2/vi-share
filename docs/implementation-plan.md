# Implementation Plan — ViShare

> Trạng thái đối chiếu mã: core, FFI, UI Android và transfer đã triển khai; resume chưa triển khai, SAS tự xác nhận và file tự nhận. Có ghi nhận transfer trên hai máy; P4 mới đo screen-off 55 giây, chưa đạt toàn bộ tiêu chí. MVP/hardening chưa hoàn tất. Chi tiết: [`todos/phase-4-android-integration.md`](todos/phase-4-android-integration.md), [`todos/p4-survival.md`](todos/p4-survival.md).
> Ngày: 2026-11-21. Quy ước: **[Fact]** · **[Assumption]** · **[Recommendation]** như các tài liệu cùng bộ.
> Nguyên tắc: PoC những phần rủi ro nhất **trước**, core test được trên desktop **trước khi** đụng Android, MVP = chia sẻ 1 file giữa 2 máy thật.
> **Todo checklist chi tiết từng phase/PoC: [`todos/`](todos/)** (tick trực tiếp khi triển khai).

---

## 1. PoC trước khi triển khai (bắt buộc)

Kế hoạch ban đầu đặt bốn câu hỏi trước khi code sản phẩm. Thực tế P1–P3 có kết quả, P4 mới một phần; các yêu cầu và acceptance dưới đây là mục tiêu, không phải khẳng định đã hoàn tất:

| # | PoC | Rủi ro nếu không làm | Kết luận cần đạt |
|---|---|---|---|
| **P1** | **P2P Network visibility + egress path** — in `getAllNetworks()`/`LinkProperties.interfaceName` trên 2 máy thật (Android 11 → mới nhất); transfer UDP với **mobile data + STA Wi-Fi bật**; capture interface egress | Thiết kế socket binding sai → blackhole, phải thiết kế lại (`android-networking.md` §2.2, §5) | P2P có hiện thành `Network` không; `Network.bindSocket` có cần không; đường egress thực sự |
| **P2** | **FD handover + build pipeline** — Kotlin `DatagramSocket` → `detachFd()` → UniFFI `Int` → Rust `UdpSocket::from_raw_fd` → `quinn::Endpoint::new` chạy trên máy Android thật (cargo-ndk + uniffi-bindgen + JNA) | Toàn bộ data-plane design phụ thuộc bước này (`dependencies.md` §5) | Endpoint QUIC chạy được trên Android với socket từ Kotlin |
| **P3** | **SAS parity** — 2 máy thật, handshake TLS, `export_keying_material` hai phía cho ra cùng giá trị, hiển thị cùng "1234 5678" | Nếu lệch (sai context/label/len) → pairing fail bí ẩn | Xác nhận exporter đồng thuận trên thiết bị thật |
| **P4** | **Screen-off / idle survival** — transfer file lớn với màn hình tắt ≥ 1 phút; FGS `connectedDevice` + `WifiLock` + QUIC keep-alive | P2P idle shutdown 150s (AOSP) nuốt transfer (`android-networking.md` §6.3) | Bộ giữ kết nối có đủ không; cần thêm bước nào |

**Thứ tự dự kiến ban đầu:** P1 → P2 (có thể song song) → P3 → P4. Thực tế PoC và mã sản phẩm cùng nằm trong repo; xem checklist để biết kết quả.

---

## 2. Các phase triển khai

```text
Phase 0  PoC (§1) + dọn workspace
Phase 1  Core: identity + TLS config + fingerprint        (desktop)
Phase 2  Pairing protocol + SAS                           (desktop, 2 endpoint)
Phase 3  Transfer protocol + BLAKE3 + FD streaming        (desktop)
Phase 4  Android integration (UniFFI, Kotlin, Wi-Fi Direct)
Phase 5  Hardening + security acceptance + device QA
─────────────────────────────────────────────────────────
MVP = xong Phase 4 với acceptance criteria đạt
```

### Phase 0 — PoC + dọn workspace

- Chạy P1–P4 (§1).
- **[Recommendation]** Gộp `crates/vishare-*` hiện tại (8 thư mục rỗng) thành **2 crate**: `vishare-core` (rlib, module `identity`/`pairing`/`transport`/`transfer`/`protocol`) + `vishare-ffi` (cdylib UniFFI) — lý do: `architecture.md` §2.1.
- Ghim dependency đúng `dependencies.md` §2 (MSRV 1.88, quinn 0.11/rustls 0.23 ring/rcgen 0.14).

**Acceptance:** PoC P1–P4 có biên bản kết luận; workspace build được `cargo test` trên desktop và `cargo ndk -t arm64-v8a build` ra `.so`.

### Phase 1 — Identity & TLS config (desktop-testable)

- `identity`: rcgen sinh key P-256 + cert self-signed (hạn 24h), fingerprint SHA-256(DER) (`pairing-protocol.md` §2).
- TLS config: custom `ServerCertVerifier` (pin fingerprint), custom `ClientCertVerifier` dự phòng (chưa bật), ALPN ban đầu `b"vishare/1"` (hiện là `b"vishare/2"`), tắt resumption (`pairing-protocol.md` §3).
- Unit test: sinh cert → fingerprint khớp golden; verifier từ chối cert sai, chấp nhận cert đúng; API rcgen 0.14 đúng (không dùng API ≤ 0.12).

**Acceptance:** `cargo test` xanh; handshake QUIC loopback với cert tự sinh thành công; fingerprint không khớp → handshake fail với lỗi đúng.

### Phase 2 — Pairing protocol (desktop, 2 endpoint)

- QR payload encode/decode (URI format, parse thủ công — `pairing-protocol.md` §4.2).
- State machine A/B (`pairing-protocol.md` §8) với timeout (QR 120s, SAS 120s).
- HELLO{sid,nonce} validation; SAS từ `export_keying_material` (label `b"vishare sas v1"`, context `sid||nonce`, 8 chữ số).
- PAIR_CONFIRM hai chiều → trạng thái Paired.

**Acceptance (integration test loopback/LAN):**
- Happy path: 2 endpoint → cùng SAS → Paired.
- Sai fingerprint → B từ chối, không có kết nối nào được mở.
- Sai `sid`/`nonce` → A đóng connection, giữ session.
- User Không khớp → session hủy, identity drop, không nhận kết nối mới trên session cũ.
- Timeout QR/SAS → hủy đúng hạn.

### Phase 3 — Transfer protocol (desktop)

- Protocol enum + framing (`architecture.md` §4): control stream postcard + length-prefix; data stream uni raw bytes.
- `TRANSFER_REQUEST/ACCEPT/REJECT/CANCEL`, `FILE_METADATA`, `FILE_COMPLETE`, `RESUME_REQUEST/ACK`.
- Streaming file → FD, BLAKE3 incremental, verify phía nhận; resume theo offset.
- **[Recommendation]** Test với FD file thật ngay từ đầu (đúng đường sẽ chạy trên Android).

**Acceptance:**
- Truyền file 0 B, 1 B, ~1 GB — BLAKE3 khớp; file đích giống file nguồn.
- Nhiều file đồng thời (2–3 data stream) không lẫn lộn.
- Cancel giữa chừng → stream đóng sạch, không leak.
- Resume sau ngắt → tiếp tục đúng offset, digest cuối khớp.
- Metadata ác ý (`../`, tên control chars) → bị chặn ở lớp Kotlin (test unit phía Kotlin) hoặc từ chối ở Rust.

### Phase 4 — Android integration

- `vishare-ffi`: `#[uniffi::export]` Session API (async → suspend, bridge Tokio), foreign trait `SessionListener` (progress, SAS ready, incoming request), error `uniffi::Error`+thiserror (`dependencies.md` §5).
- Kotlin: Wi-Fi Direct flow đúng `android-networking.md` §8 (A `createGroup`, B discover/connect, địa chỉ A từ interface), socket handover, FGS `connectedDevice`, `WifiLock`, permissions.
- UI: quét/hiện QR, màn hình SAS (bắt buộc xác nhận), dialog Accept/Reject file, progress.
- Data plane: Kotlin mở FD (SAF/MediaStore) → Rust stream → FD (`architecture.md` §3.1).

**Acceptance (2 máy thật):**
- Pairing hoàn tất bằng QR + SAS giữa 2 máy Android.
- Chia sẻ file ≥ 1 GB với mobile data + Wi-Fi STA bật (P1 đã chứng minh).
- Transfer sống qua màn hình tắt (P4).
- Từ chối transfer → không byte nào được ghi.
- Nhận file xong mở/đọc được; digest hiển thị khớp.

### Phase 5 — Hardening & security acceptance

- Chạy bộ tấn công mô phỏng (§4).
- Log audit: không secret trong log ở mọi mức (`security.md` T8).
- Timeout/cancel/reconnect matrix; fuzz nhẹ cho framing parser (postcard decode lỗi → đóng connection).
- QA thiết bị: tối thiểu 2 đời máy/2 phiên bản Android (một máy ≤ 12, một ≥ 13).

**Acceptance:** toàn bộ §4 pass; `security.md` §6 residual risks được xác nhận "đúng như công bố" (không mới).

---

## 3. Thứ tự ưu tiên (vì sao)

1. **PoC trước** — rủi ro lớn nhất là Android networking (không có API route "hiện đại", hành vi phụ thuộc thiết bị — `android-networking.md` §2). Phát hiện sai ở Phase 4 = thiết kế lại; phát hiện ở PoC = chỉnh 1 dòng.
2. **Core desktop trước Android** — logic pairing/transfer test được không cần thiết bị; vòng lặp test nhanh; Android chỉ là lớp vỏ.
3. **Một file trước, nhiều file sau** — protocol đã hỗ trợ nhiều stream nhưng MVP chỉ cần 1 file chạy thông suốt.
4. **Resume để sau cùng trong Phase 3** — nice-to-have, không cản MVP.

---

## 4. Test strategy

### 4.1 Unit & integration (desktop, `cargo test`)

| Khu vực | Test |
|---|---|
| identity | fingerprint golden value; cert sinh mới mỗi session; API rcgen 0.14 compile đúng |
| TLS verifier | pin đúng/từ chối sai; resumption disabled (bắt tay thử resumption fail) |
| pairing | state machine transition đầy đủ (mỗi nhánh error trong `pairing-protocol.md` §8–9); SAS golden (exporter giả lập → chuỗi kỳ vọng); timeout |
| protocol | framing roundtrip; length > 64 KiB → error; postcard decode rác → error; enum versioning |
| transfer | BLAKE3 khớp/sai; resume offset; cancel; nhiều stream |
| Kotlin layer | sanitize filename (path traversal, control chars); FD ownership (không double-close) |

### 4.2 Security acceptance (mô phỏng tấn công — `security.md` §4)

| # | Kịch bản | Kỳ vọng |
|---|---|---|
| S1 | Endpoint giả cert của A, B kết nối | Handshake fail ở verifier — cảnh báo MITM |
| S2 | MITM terminate 2 session (2 endpoint trung gian) | SAS hai máy lệch → user Không khớp → session hủy |
| S3 | Replay HELLO cũ từ session trước | A đóng connection (sid/nonce/exp) |
| S4 | Kết nối không có QR (biết IP) | Sai nonce → đóng, không lộ thông tin |
| S5 | Resumption attempt | Bị từ chối (resumption tắt) |
| S6 | Gửi metadata `../../x`, size sai | Từ chối / dừng đúng `size` byte, không ghi ngoài thư mục đích |

### 4.3 Device tests

- PoC P1–P4 (§1) — tái chạy trên mỗi OS version mục tiêu trước release.
- Transfer matrix: 2 máy Android khác hãng; file lớn/nhỏ; mạng yếu (ra xa AP); ngắt giữa chừng + resume.

### 4.4 Không test (ngoài phạm vi — công bố)

- Tấn công vật lý/kênh quang học, malware trên máy, DoS Wi-Fi Direct (`security.md` §7).

---

## 5. Rủi ro kỹ thuật & cách lấp

| Rủi ro | Ảnh hưởng | Lấp bằng |
|---|---|---|
| P2P không hiện `Network` trên một số OEM | Phải dựa vào local-network routing | P1; fallback `SO_BINDTODEVICE` đã ghi (`android-networking.md` §3.2) |
| UniFFI proc-macro thay đổi API | FFI phải sửa | Ghim `~0.32`; FFI là lớp mỏng |
| Quinn 0.12 ra mắt | Nâng cấp sau MVP | API ổn định giữa 0.11→0.12 dự kiến nhỏ; không block |
| P2P idle shutdown / OEM power save | Transfer ngầm bị cắt | P4; FGS + WifiLock + keep-alive; báo UI rõ khi mất nhóm |
| Người dùng bỏ qua so SAS | Mất lớp xác thực peer bằng người | Hiện tự xác nhận; đề xuất bổ sung bước Khớp/Không khớp chặn luồng nếu cần bảo đảm này |

---

## 6. Trả lời câu hỏi hoàn thành #8

**Những phần nào cần PoC trước MVP:** đúng 4 mục §1 — (P1) Network visibility + egress path với mobile data bật, (P2) FD handover + pipeline UniFFI/cargo-ndk trên máy thật, (P3) exporter SAS đồng thuận hai máy, (P4) sống sót qua màn hình tắt/idle. Trong đó **P1 là blocker thiết kế**: kết quả quyết định cơ chế bind socket trong `android-networking.md` §4.

Các câu hoàn thành #1–#7: `pairing-protocol.md` §10, `architecture.md` §5–7, `dependencies.md` §2–5, `android-networking.md` §8.

---

## 7. Ngoài phạm vi MVP (không đưa vào roadmap gần)

- Resume nâng cao (checkpoint BLAKE3 song song nhiều offset); ngay cả resume offset cơ bản hiện cũng chưa triển khai.
- Nhiều thiết bị / nhiều session song song.
- Trusted device, lịch sử transfer, tài khoản.
- Wi-Fi Aware / hotspot thay Wi-Fi Direct.
- Tự động kết nối lại không cần quét QR (persistent group) — trái nguyên tắc identity ephemeral.
- Post-quantum, chứng chỉ Android Keystore (`pairing-protocol.md` §2.4).
