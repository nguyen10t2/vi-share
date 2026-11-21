# PoC P3 — SAS parity (TLS Exporter hai phía)

> Xác nhận [`../pairing-protocol.md`](../pairing-protocol.md) §5: `quinn::Connection::export_keying_material` cho ra cùng giá trị trên 2 máy thật, và khác nhau khi có MITM 2 session.
> Rủi ro nếu bỏ qua: sai label/context/độ dài → SAS lệch → pairing fail bí ẩn trên thiết bị.

## 1. Desktop unit test (làm trước — nhanh, không cần thiết bị)

- [x] 2 endpoint quinn loopback, handshake với cert tự sinh (tái dùng config P2 — `transport::config`)
- [x] Hai phía gọi `export_keying_material(&mut [0u8;4], b"vishare sas v1", &context)` với `context = sid(16B) || nonce(16B)` — **giống hệt nhau** (`loopback_exporter_parity_over_five_sessions`)
- [x] Golden value: ghi 1 giá trị kỳ vọng cố định (với output exporter cố định trong test) để chống regression (`golden_sas_matches_reference_value` — `[0x00,0xBC,0x61,0x4E]` → `"1234 5678"`)
- [x] Format: `sas = u32::from_be_bytes(out) % 10^8` → hiển thị `"1234 5678"` — test cả format (`sas_wraps_modulo_and_groups_digits`, `sas_context_requires_fixed_lengths`)

## 2. Trên 2 máy Android thật

- [x] Dùng P2 đã chạy được: handshake QUIC Android↔Android — OPPO PLD110 (GO/server) ↔ Xiaomi 2201117SG (client) qua Wi-Fi Direct
- [x] Sau handshake (trước mọi message ứng dụng): mỗi máy tính SAS từ exporter, log + hiển thị trên màn hình — `compute_sas(sid, nonce)` qua UniFFI, log `sas(sid=… nonce=…): 1234 5678`
- [x] So trực quan 2 màn hình: **giống nhau?** — 5/5 session khớp (bảng ở Kết luận)
- [x] Lặp 5 lần (mỗi lần session mới, key mới) — 5/5 lần khớp

## 3. Kiểm tra âm — MITM 2 session (desktop)

- [x] Kẻ trung gian chạy 2 endpoint: B↔MITM (session 1), MITM↔A (session 2) — mô phỏng bằng 2 handshake loopback độc lập (`mitm_two_sessions_yield_different_sas`)
- [x] Ghi SAS từ exporter của session 1 và session 2
- [x] **Kỳ vọng:** 2 giá trị **khác nhau** — chứng minh SAS phát hiện MITM 2 session (nền cho test S2, [`../security.md`](../security.md) §4.2) — pass

## 4. Biên soi

- [x] Nếu lệch giữa 2 máy thật: kiểm tra thứ tự `sid||nonce` trong context (A sinh sid/nonce, B lấy từ QR — cả 2 phải build context giống hệt), độ dài output, label — desktop không lệch; context length được validate (`SasError::InvalidSidLength/InvalidNonceLength`)
- [x] Ghi thời điểm gọi exporter (ngay sau handshake) vào design ([`../pairing-protocol.md`](../pairing-protocol.md) §5.1) — code gọi exporter ngay sau handshake, trước mọi message ứng dụng

## Done when

- [x] 2 máy thật hiển thị cùng mã SAS qua ít nhất 5 session — 5/5
- [x] MITM 2 session cho 2 mã khác nhau (test âm pass)
- [x] Golden value đã commit vào test suite Phase 2 (`golden_sas_matches_reference_value`)

## Kết luận PoC (điền sau khi chạy)

```text
Loopback parity:           OK — 5/5 session, 2 phía cùng mã (test Rust, cert tự sinh mỗi session)
2 máy thật parity:         5/5 — OPPO PLD110/Android 16 (GO) ↔ Xiaomi 2201117SG/Android 13, Wi-Fi Direct
  session 1: 0907 9589 = 0907 9589     session 4: 1252 4710 = 1252 4710
  session 2: 6448 0130 = 6448 0130     session 5: 4983 3146 = 4983 3146
  session 3: 2848 4035 = 2848 4035     (mỗi session key mới → mã khác nhau giữa các session ✓)
MITM 2 session khác mã:    đúng — 2 session độc lập cho 2 mã khác nhau (test âm pass)
Ghi chú:
  Golden value chống regression là trên output exporter cố định (handshake thật sinh
  secret mới mỗi lần nên không golden được toàn handshake).
  sid/nonce PoC cố định (16B) để 2 máy cùng context; production sinh ngẫu nhiên từ QR (§4).
Trạng thái thực thi:        PASS — desktop + 2 máy thật đều đạt
Thiết bị thực địa:          Xiaomi 2201117SG / Android 13 + OPPO PLD110 / Android 16
```
