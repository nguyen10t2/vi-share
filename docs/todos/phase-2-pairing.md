# Phase 2 — Pairing protocol (desktop, 2 endpoint)

> Todo chi tiết. Kế hoạch: [`../implementation-plan.md`](../implementation-plan.md) §2 Phase 2.
> Đặc tả: [`../pairing-protocol.md`](../pairing-protocol.md) §4–9 (QR payload, SAS, state machine, error handling).

## 1. QR payload

- [ ] `encode_qr(...) -> String`: `vishare-pair.v1?sid=<b64url 16B>&nonce=<b64url 16B>&addr=<ip>&port=<udp>&fp=<hex 32B>&exp=<unix>` — parse thủ công, **không** thêm dependency serde_json ([`../pairing-protocol.md`](../pairing-protocol.md) §4.2)
- [ ] `decode_qr(&str) -> Result<Invitation, QrError>`: validate đủ trường, `exp` còn hạn, sid/nonce đúng độ dài
- [ ] Test roundtrip; test payload thiếu trường / sai base64 / hết hạn / sai magic version

## 2. State machine

- [ ] `PairingState` phía A: `Idle → SessionCreated → WaitingConnection → Handshaking → SasPending → Paired → Transferring → Closed` + nhánh `Cancelled` ([`../pairing-protocol.md`](../pairing-protocol.md) §8.1)
- [ ] `PairingState` phía B: `Idle → QrScanned → Connecting → Verifying → SasPending → Paired → ...` (§8.2)
- [ ] Transition hợp lệ liệt kê tường minh; transition sai → error (không silent)
- [ ] Timeout: QR 120s, handshake 30s (QUIC idle), SAS 120s, PAIR_CONFIRM 30s — mỗi timeout có test
- [ ] `Closed` = dọn sạch: đóng connection, drop identity, xóa cache SAS (test xác nhận)

## 3. Handshake lớp ứng dụng

- [ ] `Msg::Hello { sid, nonce, device_name }` bắt buộc là message đầu trên control stream; A validate `sid`+`nonce` khớp session hiện tại → sai thì đóng connection, **giữ** session
- [ ] `Msg::HelloAck { device_name }`, `Msg::PairConfirm` hai chiều → Paired chỉ khi **cả hai** confirm
- [ ] Trước khi Paired: không chấp nhận `TRANSFER_*` (test gửi sớm → bị từ chối/đóng)

## 4. SAS

- [ ] `derive_sas(connection, sid, nonce) -> String`: `export_keying_material(&mut [0u8;4], b"vishare sas v1", &(sid||nonce))` → `u32 % 10^8` → `"1234 5678"`
- [ ] Gọi ngay sau handshake, cache trong session
- [ ] Golden value từ P3 ([`p3-sas-parity.md`](p3-sas-parity.md)) — commit vào test
- [ ] Sai lệch 3 lần liên tiếp trong cùng session → hủy session (test)

## 5. Integration tests (loopback/LAN, 2 endpoint)

- [ ] **Happy path:** A tạo session → B kết nối → fingerprint khớp → cùng SAS → cả hai confirm → Paired
- [ ] **Sai fingerprint:** B từ chối, không connection nào mở, cảnh báo MITM
- [ ] **Sai sid/nonce:** A đóng connection, session vẫn chờ
- [ ] **User Không khớp:** session hủy, identity drop, không nhận connection mới trên session cũ
- [ ] **Timeout QR:** B quét QR hết hạn → không kết nối
- [ ] **Timeout SAS:** hết 120s → hủy đúng hạn
- [ ] **Cancel giữa chừng:** cả hai dọn sạch, không leak (đếm Arc/endpoint xong)

## Done when

- [ ] Toàn bộ test trên xanh trên desktop (loopback + LAN 2 tiến trình)
- [ ] State machine phủ đủ mọi nhánh lỗi trong [`../pairing-protocol.md`](../pairing-protocol.md) §9
- [ ] Sẵn sàng cho Phase 4: API Kotlin-facing đã hình dung (event SAS ready, yêu cầu confirm) — ghi vào `vishare-ffi` interface draft
