# Phase 2 — Pairing protocol (desktop, 2 endpoint)

> Todo chi tiết. Kế hoạch: [`../implementation-plan.md`](../implementation-plan.md) §2 Phase 2.
> Đặc tả: [`../pairing-protocol.md`](../pairing-protocol.md) §4–9 (QR payload, SAS, state machine, error handling). Checklist này mô tả core desktop; FFI/Android hiện tự confirm, không có nút xác nhận SAS của người dùng.

## 1. QR payload

- [x] `encode_qr(...) -> String`: `vishare-pair.v1?sid=<b64url 16B>&nonce=<b64url 16B>&addr=<ip>&port=<udp>&fp=<hex 32B>&exp=<unix>` — parse thủ công, **không** thêm dependency serde_json ([`../pairing-protocol.md`](../pairing-protocol.md) §4.2)
- [x] `decode_qr(&str) -> Result<Invitation, QrError>`: validate đủ trường, `exp` còn hạn, sid/nonce đúng độ dài
- [x] Test roundtrip; test payload thiếu trường / sai base64 / hết hạn / sai magic version

## 2. State machine

- [x] `PairingState` phía A: `Idle → SessionCreated → WaitingConnection → Handshaking → SasPending → Paired → Transferring → Closed` + nhánh `Cancelled` ([`../pairing-protocol.md`](../pairing-protocol.md) §8.1)
- [x] `PairingState` phía B: `Idle → QrScanned → Connecting → Verifying → SasPending → Paired → ...` (§8.2)
- [x] Transition hợp lệ liệt kê tường minh; transition sai → error (không silent)
- [x] Timeout: QR 120s, handshake 30s, SAS 120s, PAIR_CONFIRM 30s — hằng số + test QR hết hạn/SAS timeout
- [x] `Closed` = đóng connection, xóa cache SAS; reject drop identity

## 3. Handshake lớp ứng dụng

- [x] `Msg::Hello { sid, nonce, device_name }` bắt buộc là message đầu trên control stream; A validate `sid`+`nonce` khớp session hiện tại → sai thì đóng connection, **giữ** session
- [x] `Msg::HelloAck { device_name }`, `Msg::PairConfirm` hai chiều → Paired chỉ khi **cả hai** confirm
- [ ] Trước khi Paired: không chấp nhận `TRANSFER_*` (test gửi sớm → bị từ chối/đóng)

## 4. SAS

- [x] `derive_sas(connection, sid, nonce) -> String`: `export_keying_material(&mut [0u8;4], b"vishare sas v1", &(sid||nonce))` → `u32 % 10^8` → `"1234 5678"`
- [x] Gọi ngay sau handshake, cache trong session
- [x] Golden value từ P3 ([`p3-sas-parity.md`](p3-sas-parity.md)) — commit vào test
- [x] Sai lệch 3 lần liên tiếp trong cùng session → hủy session (test)

## 5. Integration tests (loopback/LAN, 2 endpoint)

- [x] **Happy path:** A tạo session → B kết nối → fingerprint khớp → cùng SAS → cả hai confirm → Paired
- [x] **Sai fingerprint:** B từ chối ở verifier (handshake fail)
- [x] **Sai sid/nonce:** A đóng connection, session vẫn chờ
- [x] **User Không khớp:** session hủy, identity drop, không nhận connection mới trên session cũ
- [x] **Timeout QR:** B quét QR hết hạn → không kết nối
- [x] **Timeout SAS:** hết 120s → hủy đúng hạn
- [ ] **Cancel giữa chừng:** cả hai dọn sạch, không leak (đếm Arc/endpoint xong)

## Done when

- [ ] Toàn bộ test trên xanh trên desktop (loopback in-process) — các mục test chưa tick phía trên chưa được xác nhận
- [ ] State machine phủ đủ mọi nhánh lỗi trong [`../pairing-protocol.md`](../pairing-protocol.md) §9
- [ ] Sẵn sàng cho Phase 4: API Kotlin-facing đã hình dung (event SAS ready, yêu cầu confirm) — ghi vào `vishare-ffi` interface draft
