# Phase 3 — Transfer protocol (desktop)

> Todo chi tiết. Kế hoạch: [`../implementation-plan.md`](../implementation-plan.md) §2 Phase 3.
> Đặc tả: [`../architecture.md`](../architecture.md) §3–4 (stream layout, message enum, framing). Test với **FD file thật** ngay từ đầu — đúng đường sẽ chạy trên Android.

## 1. Protocol & framing

- [x] `enum Msg` theo [`../architecture.md`](../architecture.md) §4.2 (variant resume chưa có engine): `TransferRequest/Accept/Reject/Cancel`, `FileMetadata`, `FileComplete`, `ResumeRequest/ResumeAck` (+ các message pairing Phase 2)
- [x] Framing: `[u32 LE length][postcard payload]`, max 64 KiB/message
- [x] Test: roundtrip mọi variant; length > 64 KiB → error; postcard decode rác → error, reader dừng

## 2. Stream engine

- [x] Control stream: 1 bidirectional, client mở (ghi byte đầu tiên — [`../architecture.md`](../architecture.md) §3.2)
- [x] Data stream: 1 uni stream/file, người gửi mở, `[u64 LE file_id]` + raw bytes đúng `size` byte từ `FileMetadata`, đóng stream = hết file
- [x] Core hỗ trợ `TRANSFER_REQUEST` → Accept/Reject; UI Android hiện tự Accept, không hỏi người dùng từng file
- [x] Streaming qua FD: đọc từ FD nguồn → QUIC; QUIC → ghi FD đích (**không** buffer toàn file trong RAM)
- [x] BLAKE3 incremental: hash trong lúc stream (cả 2 phía), `FILE_COMPLETE{blake3}` → phía nhận verify
- [x] `TRANSFER_CANCEL`: bên nhận dừng ở chunk kế tiếp, bên gửi dừng stream
- [x] Nhiều transfer song song: `HashMap<u64, TransferState>`, mỗi file stream riêng, không lẫn

## 3. Resume

- [ ] `RESUME_REQUEST{file_id, offset}` → `RESUME_ACK{offset}` → gửi tiếp từ offset (BLAKE3 incremental phía nhận tự duy trì phần đã có)
  - shortcut: chưa triển khai — MVP 1 file chạy thông suốt trước ([`../implementation-plan.md`](../implementation-plan.md) §3)
- [ ] Offset vượt `size` / lệch stream → error, hủy transfer đó
- [ ] **[Recommendation]** Resume là mức tối giản theo offset — nâng cấp sau nếu cần ([`../implementation-plan.md`](../implementation-plan.md) §7)

## 4. Tests

- [x] File 0 B, 1 B, 1 MB, ~1 GB: BLAKE3 khớp, file đích giống nguồn (so byte)
- [x] 2–3 file đồng thời: hoàn tất đúng, không lẫn metadata
- [ ] Cancel giữa chừng: stream đóng sạch, partial file không được đánh dấu hoàn tất
  - shortcut: đã có cờ cancel (`TRANSFER_CANCEL` set cờ cả 2 phía, test cờ + test bỏ trả lời → transfer lỗi); chưa có test tích hợp hủy giữa lúc đang truyền
- [ ] Resume sau ngắt (đóng connection giữa chừng, kết nối lại): tiếp tục đúng offset, digest cuối khớp
- [x] BLAKE3 sai (bịa digest) → báo lỗi, không hoàn tất
- [x] Metadata ác ý: `filename = "../../x"`, control chars, size ảo (thiếu/thừa byte so với khai báo) → từ chối / dừng đúng `size`

## Done when

- [x] `cargo test` xanh, gồm test ≥ 1 GB (đánh dấu `#[ignore]` cho test nặng, chạy trong CI nightly)
- [x] Mọi message trong spec có test roundtrip; framing error dừng reader (chưa đóng connection chủ động)
- [x] API transfer sẵn sàng gắn vào `vishare-ffi`: `send_file_fd(fd, name)` / `Target::Fd(fd)`, hỏi người dùng qua `Decision::Ask` (`Receiver::next_request`/`accept`/`reject`)
  - shortcut: chưa có callback progress — UI poll `wait_result` (nâng cấp khi làm `SessionListener`)
