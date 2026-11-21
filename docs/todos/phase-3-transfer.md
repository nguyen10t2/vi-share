# Phase 3 — Transfer protocol (desktop)

> Todo chi tiết. Kế hoạch: [`../implementation-plan.md`](../implementation-plan.md) §2 Phase 3.
> Đặc tả: [`../architecture.md`](../architecture.md) §3–4 (stream layout, message enum, framing). Test với **FD file thật** ngay từ đầu — đúng đường sẽ chạy trên Android.

## 1. Protocol & framing

- [ ] `enum Msg` đúng [`../architecture.md`](../architecture.md) §4.2: `TransferRequest/Accept/Reject/Cancel`, `FileMetadata`, `FileComplete`, `ResumeRequest/ResumeAck` (+ các message pairing Phase 2)
- [ ] Framing: `[u32 LE length][postcard payload]`, max 64 KiB/message
- [ ] Test: roundtrip mọi variant; length > 64 KiB → error; postcard decode rác → error → **đóng connection** (không đoán ý peer)

## 2. Stream engine

- [ ] Control stream: 1 bidirectional, client mở (ghi byte đầu tiên — [`../architecture.md`](../architecture.md) §3.2)
- [ ] Data stream: 1 uni stream/file, người gửi mở, raw bytes đúng `size` byte từ `FileMetadata`, đóng stream = hết file
- [ ] `TRANSFER_REQUEST` → người nhận **phải** Accept/Reject (user authorization — không auto-accept)
- [ ] Streaming qua FD: đọc từ FD nguồn → QUIC; QUIC → ghi FD đích (**không** buffer toàn file trong RAM)
- [ ] BLAKE3 incremental: hash trong lúc stream (cả 2 phía), `FILE_COMPLETE{blake3}` → phía nhận verify
- [ ] `TRANSFER_CANCEL`: đóng data stream, dọn `TransferState`, không leak
- [ ] Nhiều transfer song song: `HashMap<u64, TransferState>`, mỗi file stream riêng, không lẫn

## 3. Resume

- [ ] `RESUME_REQUEST{file_id, offset}` → `RESUME_ACK{offset}` → gửi tiếp từ offset (BLAKE3 incremental phía nhận tự duy trì phần đã có)
- [ ] Offset vượt `size` / lệch stream → error, hủy transfer đó
- [ ] **[Recommendation]** Resume là mức tối giản theo offset — nâng cấp sau nếu cần ([`../implementation-plan.md`](../implementation-plan.md) §7)

## 4. Tests

- [ ] File 0 B, 1 B, 1 MB, ~1 GB: BLAKE3 khớp, file đích giống nguồn (so byte)
- [ ] 2–3 file đồng thời: hoàn tất đúng, không lẫn metadata
- [ ] Cancel giữa chừng: stream đóng sạch, partial file không được đánh dấu hoàn tất
- [ ] Resume sau ngắt (đóng connection giữa chừng, kết nối lại): tiếp tục đúng offset, digest cuối khớp
- [ ] BLAKE3 sai (bịa digest) → báo lỗi, không hoàn tất
- [ ] Metadata ác ý: `filename = "../../x"`, control chars, size ảo (thiếu/thừa byte so với khai báo) → từ chối / dừng đúng `size`

## Done when

- [ ] `cargo test` xanh, gồm test ≥ 1 GB (đánh dấu `#[ignore]` cho test nặng, chạy trong CI nightly)
- [ ] Mọi message trong spec có test; framing error → đóng connection đúng hành vi
- [ ] API transfer sẵn sàng gắn vào `vishare-ffi` (nhận FD `i32`, callback progress)
