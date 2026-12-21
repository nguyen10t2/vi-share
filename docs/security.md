# Security Review — ViShare

> Trạng thái: threat model và mục tiêu bảo mật; core và Android đã triển khai một phần. Các biện pháp đề xuất không mặc nhiên đang được thực thi; khác biệt quan trọng là tự xác nhận SAS và tự nhận file (§6).
> Ngày: 2026-11-21. Quy ước: **[Fact]** kiểm chứng nguồn chính thức · **[Assumption]** suy luận · **[Recommendation]** đề xuất.
> Tài liệu này đánh giá **đúng phạm vi thiết kế** — không tuyên bố chống được threat nằm ngoài phạm vi (§7). Receiver adb/smoke chỉ export ở bản debug; `TransferRunner` không còn ghi SAS vào log, nhưng audit log không secret vẫn chưa đạt (vẫn log SSID/tên file).

---

## 1. Phân định bốn khái niệm (không trộn lẫn)

| Khái niệm | Câu trả lời | Cơ chế trong ViShare |
|---|---|---|
| **TLS encryption** | Dữ liệu trên đường truyền có bị nghe/sửa không? | TLS 1.3 trong QUIC (Rustls) — mã hóa + toàn vẹn record, forward secrecy |
| **Peer authentication** | Đầu kia có đúng là thiết bị mình nghĩ không? | (a) Máy: fingerprint SHA-256(cert ephemeral) ghim từ QR · (b) Người: SAS từ TLS Exporter, so sánh hai chiều |
| **User authorization** | Người dùng có **đồng ý** truyền file không? | Phiên do người dùng mở (bấm Nhận/Gửi) + **QR chỉ hiện trên máy A**; trong phiên đã pin, file được nhận tự động vào `Download/ViShare/` (xem §6 mục 1) |
| **File integrity** | File nhận có nguyên vẹn như file gửi không? | BLAKE3-256 digest trong FILE_COMPLETE, verify phía nhận |

**[Fact]** TLS 1.3 cung cấp encryption + integrity kênh; **không** cung cấp user authorization. ViShare **không** triển khai E2EE application-layer — mọi bảo mật dữ liệu nằm ở TLS.

---

## 2. Security Assumptions

1. **[Assumption]** Hai máy tham gia là trung thực ở mức OS: không root, không malware đọc RAM/process của app.
2. **[Assumption]** Kênh quang học (màn hình hiển thị QR) là trung thực — attacker không giả mạo được màn hình của người đối diện.
3. **[Assumption]** Từ v0.1, SAS **hiển thị để đối chiếu bằng mắt nhưng không bắt bấm** (Rust tự xác nhận). Bảo vệ máy-máy còn nguyên (pin fingerprint từ QR); bảo vệ người-người chỉ còn ở mức "nhìn thấy số khác thì bấm Kết thúc phiên" — xem §6 mục 1.
4. **[Assumption]** Mạng vật lý (Wi-Fi Direct group) có thể bị attacker trong tầm phát tham gia/tấn công — đây là threat model chính.
5. **[Fact]** TLS 1.3 + Rustls + Quinn được cộng đồng kiểm toán rộng rãi; ViShare không sửa đổi crypto primitives.
6. **[Assumption]** Thời gian session: identity ephemeral sống vài phút — window tấn công nhỏ, nhưng không vì thế mà bỏ qua timeout.

---

## 3. Threat Model

| # | Threat | Attacker | Mục tiêu |
|---|---|---|---|
| T1 | MITM chủ động | Thiết bị trong cùng Wi-Fi Direct group / rogue GO | Đọc/sửa file, giả danh peer |
| T2 | Certificate substitution | Như T1 | Làm B tin attacker là A |
| T3 | Replay | Bắt gói tin, phát lại | Truyền lại dữ liệu/ lệnh cũ |
| T4 | Unauthorized peer | Thiết bị trong group biết địa chỉ A | Kết nối, nhận file trái phép |
| T5 | QR invitation leakage | Chụp/lan truyền QR (ảnh chụp màn hình, camera) | Giả danh B |
| T6 | Pairing timeout / treo session | Attacker hoặc bug | Chiếm session, chặn pairing thật |
| T7 | Session hijacking | Thiết bị trong group | Chặn kết nối của B, thay thế |
| T8 | Secret leakage qua log/disk | Attacker có quyền đọc app storage/logcat | Lấy private key, token |
| T9 | Malicious file metadata | Peer ác ý (B giả mạo hoặc A giả mạo) | Ghi đè file hệ thống, khai thác parser |
| T10 | Đánh cắp file trên đường truyền | Nghe thụ động | Đọc nội dung file |

---

## 4. Attack Scenarios & Mitigations

### T1 — MITM chủ động

**Kịch bản:** attacker nằm trong Wi-Fi Direct group, terminate TLS hai đầu (2 session), relay hoặc giả mạo.

| Bước | Phòng vệ | Lớp |
|---|---|---|
| Giả cert của A | B so `SHA-256(cert DER)` với `fp` trong QR — sai thì handshake fail ngay trong `ServerCertVerifier` | Peer auth (máy) |
| Terminate 2 session | Hai session ⇒ 2 `exporter_master_secret` khác nhau ⇒ **SAS hai máy không khớp** (RFC 8446 §7.5: exporter bind vào handshake) | Peer auth (người) |
| Relay trong suốt | TLS 1.3 — không đọc/sửa được | TLS encryption |

**Giới hạn triển khai:** pin được kiểm tự động, nhưng SAS không chặn phiên: chỉ phát hiện khác biệt nếu người dùng tự so sánh và hành động kịp thời. Không thể coi hai lớp đều bắt buộc hay đảm bảo phát hiện MITM.

### T2 — Certificate substitution

Giống T1 bước 1. Thêm:
- Cert sinh mới mỗi session ⇒ không có "cert cũ" để thu gom/replay.
- **[Fact]** Custom verifier **không** kiểm chain/CA (không có PKI) — kiểm đúng một việc: fingerprint. `WebPkiServerVerifier` không dùng được với mô hình này (yêu cầu trust anchor).
- **[Recommendation]** Khi fingerprint fail: hiển thị cảnh báo rõ ("có thể bị nghe trộm"), **không** hiện fingerprint của attacker để tránh social-engineering "bấm tiếp".

### T3 — Replay

| Vector | Phòng vệ | Ghi chú |
|---|---|---|
| Replay TLS handshake | Key share ephemeral mỗi handshake; replay không qua được Finished | **[Fact]** TLS 1.3 |
| Replay record (message cũ) | Per-record nonce/keys; AEAD fail (RFC 8446 §5.3) | **[Fact]** |
| Replay message ứng dụng ở lớp mới | `HELLO` bắt buộc `sid`+`nonce` từ QR; QR có `exp`; A chỉ có 1 session mở | **[Recommendation]** |
| Resumption/0-RTT replay | Tắt resumption (`Resumption::disabled()`), 0-RTT default tắt | **[Fact]** 0-RTT replayable theo RFC 8446 §8 |

### T4 — Unauthorized peer

**Kịch bản:** thiết bị trong group quét được IP của A, kết nối mà không có QR.

- Không có `nonce` trong HELLO → A đóng connection (không lộ gì).
- Nếu attacker có cả QR (xem T5) → vẫn phải qua SAS; A thấy "1234 5678" còn máy B thật hiển thị số khác/không có → người dùng bấm Kết thúc phiên (không còn bước chặn tự động).
- **[Recommendation]** UI của A khi có kết nối đến: chỉ hiện "Thiết bị X muốn ghép nối — mã: 1234 5678", không hiện nội dung file nào trước khi paired.

### T5 — QR invitation leakage

**Kịch bản:** QR bị chụp lại (camera, screen recording, ảnh gửi nhầm) trong hạn 120 giây.

- **[Assumption]** `nonce` trong QR là possession token: attacker dùng QR cũ kết nối được tới A.
- SAS chỉ hỗ trợ phát hiện nếu người dùng thực sự so sánh với đúng thiết bị và kết thúc phiên khi có bất thường; mã bị lộ có thể cho phép attacker kết nối trước. Không có bước xác nhận chặn tự động.
- Giới hạn honest: nếu attacker có QR **và** giả mạo được cả liên lạc thoại với người dùng A (social engineering) → nằm ngoài phạm vi (§7).
- **[Recommendation]** Giảm window: QR hạn 120s, chỉ hiển thị màn hình (không lưu, không gửi qua kênh khác), đổi QR mỗi session.

### T6 — Pairing timeout / treo session

- Session hết hạn (QR 120s, chờ SAS 120s) → tự hủy, drop identity, đóng endpoint.
- **[Recommendation]** Một session pairing tại một thời điểm trên A — không có hàng đợi session dở dang (chống nhầm lẫn và giảm surface).
- Attacker flood kết nối vào A: QUIC `max_idle_timeout` + giới hạn 1 kết nối pairing song song; các kết nối sai HELLO bị đóng ngay. **[Assumption]** Chống DoS đầy đủ không phải mục tiêu MVP (Wi-Fi Direct group đã giới hạn số thiết bị).

### T7 — Session hijacking

- `sid` 128-bit ngẫu nhiên — không đoán được; nhầm session là không thể nếu không có QR.
- Kết nối vào đúng `sid` nhưng sai `nonce` → đóng ngay.
- Sau khi paired: control stream gắn với QUIC connection đã xác nhận; connection mới phải pairing lại từ đầu (không có "transfer ticket" tái sử dụng).

### T8 — Secret leakage qua log/disk

| Vector | Phòng vệ |
|---|---|
| Private key ghi disk | Key chỉ tồn tại trong RAM (rcgen sinh, dùng cho rustls config, drop cuối session). **Không** `serialize_pem`/`serialize_der` ra file ở bất kỳ đâu |
| Log in secret | **[Recommendation]** Quy ước code: không `Debug`/log key, cert DER, nonce, giá trị exporter, SAS ở mức INFO+. Log fingerprint (công khai với peer) thì được |
| Crash dump / backup | **[Recommendation]** Không khai báo `allowBackup` nhạy cảm; secret không nằm trong file nên backup không chứa |
| Zeroize | **[Assumption]** Không đảm bảo zeroize triệt để trên RAM (compiler/CPU copy). Chấp nhận — đền bù bằng vòng đời session ngắn |

### T9 — Malicious file metadata

**Kịch bản:** peer gửi `FILE_METADATA` với tên file `../../etc/passwd`, kích thước ảo, path tuyệt đối, tên thiết bị control chars.

| Vector | Phòng vệ |
|---|---|
| Path traversal | **[Recommendation]** Rust **không** quyết định đường dẫn đích — Kotlin mở file đích (trong thư mục Downloads của app, `MediaStore`/SAF) và bàn giao FD. Rust chỉ stream byte → FD. Tên file do Kotlin sanitize (basename, chặn `..`, chặn ký tự điều khiển, giới hạn độ dài) |
| Kích thước ảo / disk bomb | Khai báo size trong FILE_METADATA; Kotlin kiểm dung lượng trống trước khi ACCEPT; Rust dừng khi đủ `size` byte; BLAKE3 verify cuối |
| Tên file khai thác UI | Escape ký tự điều khiển/RTL override khi hiển thị (Kotlin layer) |
| Digest sai | BLAKE3 tính lại phía nhận — sai → báo lỗi, không đánh dấu hoàn tất |

**[Recommendation]** FILE_METADATA gồm: `filename` (basename UTF-8), `size` (u64), `blake3` (32B), `file_id`. Không chứa path, không chứa URL.

### T10 — Nghe thụ động

TLS 1.3 mã hóa toàn bộ payload (kể cả metadata file — nằm trên control stream trong TLS). **[Fact]** Không có gì để bổ sung; traffic analysis (kích thước, thời điểm) nằm ngoài phạm vi — Wi-Fi Direct group đã kín đáo về mặt vật lý.

---

## 5. Ma trận phòng vệ tổng hợp

| Threat | TLS 1.3 | Fingerprint pin | SAS + user confirm | Timeout/session mgmt | BLAKE3 | Input validation |
|---|---|---|---|---|---|---|
| T1 MITM | ✅ (relay) | ✅ (giả cert) | Có điều kiện: người dùng phải tự so SAS | | | |
| T2 Cert substitution | | ✅ | ✅ | | | |
| T3 Replay | ✅ | | | ✅ | | |
| T4 Unauthorized peer | | | ✅ | ✅ (nonce/HELLO) | | |
| T5 QR leakage | | | Có điều kiện: người dùng phải tự so SAS | Giới hạn thời gian (exp 120s), không ngăn dùng mã bị lộ trong hạn | | |
| T6 Timeout/treo | | | | ✅ | | |
| T7 Session hijacking | ✅ | | | ✅ (sid) | | |
| T8 Secret leakage | | | | ✅ (vòng đời) | | quy ước log |
| T9 Bad metadata | | | | | ✅ (size/hash) | ✅ (Kotlin path) |
| T10 Eavesdrop | ✅ | | | | | |

---

## 6. Residual Risks (giới hạn còn tồn tại)

1. **SAS không còn chặn luồng (quyết định UX v0.1)** — trước đây hai bên phải bấm Khớp; nay
   `accept()`/`connect()` tự xác nhận và file đến được nhận tự động. Hệ quả: người dùng chỉ
   có thể phát hiện MITM bằng cách tự so SAS, nhưng không đảm bảo người dùng so trước khi file được nhận.
   - Vẫn còn: pin fingerprint SHA-256 từ QR (kẻ không thấy QR không bắt tay được), session
     ephemeral ngắn, file chỉ ghi vào `Download/ViShare/`, không tự mở/chạy file.
   - Đã mất: bước "đồng ý từng file" và "đồng ý ghép nối" do người bấm.
   - Nếu cần mô hình chặt hơn: bật lại dialog xác nhận trước `accept_transfer` (hook đã có
     trong `TransferViewModel.accept`), hoặc thêm "chỉ nhận từ thiết bị đã tin cậy" ở v0.2.
2. **[Assumption]** Attacker can thiệp kênh quang học (giả màn hình A với B) → ngoài phạm vi.
3. **DoS ở tầng Wi-Fi Direct** (chiếm channel, flood) → không chống trong MVP.
4. **Máy đã bị compromise (root/malware)** → đọc được RAM, file, mọi secret. Ngoài phạm vi.
5. **Zeroize không tuyệt đối** trên RAM Android — chấp nhận với vòng đời session ngắn.
6. **Malicious peer sau khi paired** (B hợp lệ nhưng ác ý) → T9 là tuyến phòng thủ; app không thực thi lệnh từ file metadata (không có "open with" tự động).

---

## 7. Out of Scope — công khai không bảo vệ

- Thiết bị đã bị root/malware/attacker vật lý.
- Kênh quang học (màn hình, camera, social engineering giọng nói).
- Ẩn danh/metadata traffic (ai chia sẻ cho ai, bao nhiêu byte).
- Chống thu hồi (revocation) — identity ephemeral không có gì để thu hồi.
- Bảo vệ file **sau khi** đã ghi vào máy nhận (quyền truy cập file là của Android/SAF).
- Multi-device pairing, trusted device, tài khoản — không có trong thiết kế.
- Post-quantum — TLS 1.3 với X25519/P-256 hiện tại; theo dõi rustls (aws-lc-rs đã có PQ) nhưng **không** đưa vào MVP.

---

## 8. Kết luận hoàn thành tiêu chí

- **Xác thực hai chiều:** fingerprint (máy, B→A một chiều) + SAS (người, hai chiều) — chi tiết `docs/pairing-protocol.md` §3, §5.
- **Chống MITM:** 2 lớp độc lập: pin tự động + SAS bind vào TLS session qua exporter.
- **Chống replay:** TLS 1.3 (handshake/record) + `sid`/`nonce`/`exp` ở lớp ứng dụng + tắt resumption/0-RTT.
- **Không tuyên bố quá:** các mục §6–§7 được công khai là giới hạn, không che giấu.

---

## Nguồn tham khảo

- [RFC 8446 — TLS 1.3](https://www.rfc-editor.org/rfc/rfc8446.html): §5.3 per-record nonce, §7.5 exporters, §8 0-RTT anti-replay, Appendix E (security properties)
- [docs.rs/quinn 0.11.12](https://docs.rs/quinn/0.11.12/quinn/struct.Connection.html) — `export_keying_material`
- [docs.rs/rustls 0.23](https://docs.rs/rustls/0.23.31/rustls/) — custom verifier traits, resumption defaults
- Thiết kế pairing: `docs/pairing-protocol.md` (cùng bộ tài liệu)
