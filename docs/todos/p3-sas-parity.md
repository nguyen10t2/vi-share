# PoC P3 — SAS parity (TLS Exporter hai phía)

> Xác nhận [`../pairing-protocol.md`](../pairing-protocol.md) §5: `quinn::Connection::export_keying_material` cho ra cùng giá trị trên 2 máy thật, và khác nhau khi có MITM 2 session.
> Rủi ro nếu bỏ qua: sai label/context/độ dài → SAS lệch → pairing fail bí ẩn trên thiết bị.

## 1. Desktop unit test (làm trước — nhanh, không cần thiết bị)

- [ ] 2 endpoint quinn loopback, handshake với cert tự sinh (tái dùng Phase 1 nếu đã có)
- [ ] Hai phía gọi `export_keying_material(&mut [0u8;4], b"vishare sas v1", &context)` với `context = sid(16B) || nonce(16B)` — **giống hệt nhau**
- [ ] Golden value: ghi 1 giá trị kỳ vọng cố định (với key/secret cố định trong test) để chống regression
- [ ] Format: `sas = u32::from_be_bytes(out) % 10^8` → hiển thị `"1234 5678"` — test cả format

## 2. Trên 2 máy Android thật

- [ ] Dùng P2 đã chạy được: handshake QUIC Android↔Android
- [ ] Sau handshake (trước mọi message ứng dụng): mỗi máy tính SAS từ exporter, log + hiển thị trên màn hình
- [ ] So trực quan 2 màn hình: **giống nhau?**
- [ ] Lặp 5 lần (mỗi lần session mới, key mới) — 5/5 lần khớp?

## 3. Kiểm tra âm — MITM 2 session (desktop)

- [ ] Kẻ trung gian chạy 2 endpoint: B↔MITM (session 1), MITM↔A (session 2)
- [ ] Ghi SAS từ exporter của session 1 và session 2
- [ ] **Kỳ vọng:** 2 giá trị **khác nhau** — chứng minh SAS phát hiện MITM 2 session (nền cho test S2, [`../security.md`](../security.md) §4.2)

## 4. Biên soi

- [ ] Nếu lệch giữa 2 máy thật: kiểm tra thứ tự `sid||nonce` trong context (A sinh sid/nonce, B lấy từ QR — cả 2 phải build context giống hệt), độ dài output, label
- [ ] Ghi thời điểm gọi exporter (ngay sau handshake) vào design ([`../pairing-protocol.md`](../pairing-protocol.md) §5.1)

## Done when

- [ ] 2 máy thật hiển thị cùng mã SAS qua ít nhất 5 session
- [ ] MITM 2 session cho 2 mã khác nhau (test âm pass)
- [ ] Golden value đã commit vào test suite Phase 2

## Kết luận PoC (điền sau khi chạy)

```text
Loopback parity:           OK / lệch (chi tiết)
2 máy thật parity:         5/5 / x/y (ghi)
MITM 2 session khác mã:    đúng / sai (nguy hiểm nếu "sai")
Ghi chú:
Trạng thái thực thi:        CHƯA CHẠY — phụ thuộc P2 và thiết bị Android thật
Thiết bị thực địa:          Xiaomi 2201117SG / Android 13 + OPPO PLD110 / Android 16
```
