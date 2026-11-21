# Phase 4 — Android integration (MVP)

> Todo chi tiết. Kế hoạch: [`../implementation-plan.md`](../implementation-plan.md) §2 Phase 4.
> Tài liệu nền: [`../android-networking.md`](../android-networking.md) §8 (luồng tích hợp tối thiểu), [`../dependencies.md`](../dependencies.md) §5 (FFI). Kết luận P1–P4 phải sẵn trước.

## 1. `vishare-ffi` (UniFFI)

- [ ] Object `Session` (`Arc<T>`) với `#[uniffi::export]`:
  - `async fn` → Kotlin `suspend`; bridge sang global Tokio runtime (`runtime.spawn` + await JoinHandle — pattern chính thức, [`../dependencies.md`](../dependencies.md) §5)
  - `create_session(...) -> String` (QR payload), `start_endpoint(fd: i32, ...)`, `connect(qr: String)`, `confirm_pairing()`, `reject_pairing()`, `request_transfer(fd: i32, name: String, size: u64)`, `accept_transfer(file_id: u64, fd: i32)`, `reject_transfer(file_id: u64)`, `cancel_transfer(file_id: u64)`, `close_session()`
- [ ] Foreign trait `SessionListener` (`#[uniffi::export(with_foreign)]`): `on_sas_ready(sas: String)`, `on_pairing_incoming(name: String)`, `on_transfer_incoming(meta)`, `on_progress(file_id, sent, total)`, `on_complete(file_id, blake3_hex)`, `on_error(err)`
  - Method trả `Result<_, E>` (bắt buộc với foreign trait); tham số truyền by value
- [ ] Errors: `#[derive(thiserror::Error, uniffi::Error)]`, `flat_error` cho lỗi opaque (io/quinn)
- [ ] Tokio worker gọi Kotlin: attach thread trong `on_thread_start` ([`../dependencies.md`](../dependencies.md) §5)

## 2. Kotlin — networking

- [ ] Wi-Fi Direct flow theo [`../android-networking.md`](../android-networking.md) §8:
  - A: `createGroup()` → địa chỉ A từ interface `WifiP2pGroup.getInterface()` (né anonymize)
  - B: `discoverPeers`/`connect` hoặc join-by-credentials (API 29+)
  - Broadcast `WIFI_P2P_CONNECTION_CHANGED_ACTION` với `RECEIVER_NOT_EXPORTED` (API 33+)
- [ ] Socket handover đúng kết luận P1: `DatagramSocket` bind `(ipP2p, port)` → (nếu có) `network.bindSocket` → `detachFd()` → `start_endpoint(fd, ...)`
- [ ] Permissions runtime (Android 13+: `NEARBY_WIFI_DEVICES`; cũ hơn: `ACCESS_FINE_LOCATION`)

## 3. Kotlin — lifecycle & file

- [ ] FGS `foregroundServiceType="connectedDevice"` bắt đầu từ user action, kèm `WifiLock` ([`../android-networking.md`](../android-networking.md) §6)
- [ ] File I/O: gửi — SAF/MediaStore mở FD nguồn → `request_transfer(fd, ...)`; nhận — mở FD đích **trong thư mục Downloads của app** (sanitize tên file: basename, chặn `..`, control chars) → `accept_transfer(file_id, fd)`
- [ ] FD ownership: sau `detachFd()` Kotlin không close; Rust đóng khi transfer xong

## 4. UI (MVP tối giản)

- [ ] Màn hình ghép nối: nút "Tạo lời mời" (hiện QR) / "Quét QR"
- [ ] Màn hình SAS: hiện `"1234 5678"` + 2 nút **Khớp / Không khớp** (không có nút bỏ qua — [`../security.md`](../security.md) §6)
- [ ] Dialog Accept/Reject khi có transfer đến (hiện tên file + kích thước)
- [ ] Progress theo file; màn hình hoàn tất (hiện digest BLAKE3 rút gọn)

## 5. Acceptance (2 máy thật)

- [ ] Pairing hoàn tất bằng QR + SAS giữa 2 máy Android
- [ ] Chia sẻ file ≥ 1 GB với **mobile data + STA Wi-Fi bật**
- [ ] Transfer sống qua màn hình tắt ≥ 1 phút (theo P4)
- [ ] Từ chối transfer → không byte nào được ghi
- [ ] File nhận mở/đọc được, digest khớp
- [ ] Kết thúc phiên: đóng connection, Wi-Fi Direct group dọn sạch, FGS/WifiLock release

## Done when

- [ ] Toàn bộ acceptance trên đạt → **MVP hoàn tất**
- [ ] Không secret trong logcat ở mọi mức log
