# Phase 4 — Android integration (MVP)

> Todo chi tiết. Kế hoạch: [`../implementation-plan.md`](../implementation-plan.md) §2 Phase 4.
> Tài liệu nền: [`../android-networking.md`](../android-networking.md) §8 (luồng tích hợp tối thiểu), [`../dependencies.md`](../dependencies.md) §5 (FFI). Kết luận P1–P4 phải sẵn trước.

## UI + Headless transfer MVP — **truyền file 2 máy thật đã chạy xong (2026-11-28)**

UI chính: `TransferActivity` (shell) + `ui/TransferScreen` (thuần Compose) +
`transfer/TransferViewModel` (MVVM — `StateFlow<TransferUiState>` + `TransferActions`) —
ghép nối bằng mã mời text (copy/dán), màn SAS với 2 nút **Khớp / Không khớp**, dialog
Nhận/Từ chối file đến, chọn file gửi bằng SAF picker (`OpenDocument`), màn hoàn tất
(size + BLAKE3). Theme 3 chế độ (sáng/tối/hệ thống) + ngôn ngữ vi/en — đổi tức thì
qua `ui/UiSettings`, lưu `SharedPreferences`. Màn PoC cũ (`MainActivity`) giữ sau nút **PoC** —
**ghi nhớ: xóa nút + màn PoC khi hoàn thành v0.1.0** (chỉ giữ cho dev tới lúc đó).

Luồng headless qua `adb broadcast` (`TransferTriggerReceiver` + `TransferRunner`) vẫn
giữ để test không cần UI.

Build đã đóng **cả 2 ABI** `arm64-v8a` + `armeabi-v7a` — máy Xiaomi V2217 là 32-bit,
nếu chỉ đóng arm64 thì JNA báo `libvishare_ffi.so not found`.

Luồng Wi-Fi Direct chạy trên OPPO PLD110 (GO) nhưng `createGroup`/`discoverPeers`
bị OEM chặn trên Xiaomi V2217 → có action fallback `LAN_*` dùng Wi-Fi LAN hiện hữu:

```sh
# A (Xiaomi 10HD16066B0008E, 192.168.1.100) — host:
adb -s 10HD16066B0008E shell am broadcast -a dev.vishare.app.transfer.LAN_HOST \
  -n dev.vishare.app/.transfer.TransferTriggerReceiver

# Đọc dòng INVITATION=... từ logcat A, base64 hoá (payload có '&'):
adb -s 3B65AL00Z2Z00000 shell am broadcast -a dev.vishare.app.transfer.LAN_CLIENT \
  -n dev.vishare.app/.transfer.TransferTriggerReceiver --es payload_b64 "$B64"

# So sánh SAS trên 2 máy, rồi confirm (B trước, A sau ~2s vì OEM delay broadcast):
adb -s 3B65AL00Z2Z00000 shell am broadcast -a dev.vishare.app.transfer.CONFIRM \
  -n dev.vishare.app/.transfer.TransferTriggerReceiver
adb -s 10HD16066B0008E shell am broadcast -a dev.vishare.app.transfer.CONFIRM \
  -n dev.vishare.app/.transfer.TransferTriggerReceiver
```

**Kết quả:** SAS `4946 0148` khớp 2 máy; B gửi `sample.bin` 1,048,576 B;
A nhận `.../files/received/sample.bin`; BLAKE3 `74cb…0343` và MD5
`8f293a2f6c19b345152f7a49bb4c643c` giống hệt 2 đầu.

shortcut: QR/SAS confirm bằng adb + file mẫu create-if-missing; thay bằng
SAF/MediaStore + UI confirm khi tích hợp MVP giao diện. Chưa test P4 screen-off,
chưa test file ≥ 1 GB trên thiết bị.

## 1. `vishare-ffi` (UniFFI) — **đã xong (desktop test)**

- [x] Object `Session` (`Arc<T>`) với `#[uniffi::export]`:
  - `host_from_fd(fd, advertise_ip?, name) -> Session` (máy A), `client(payload, name) -> Session` (máy B)
  - `invitation_payload() -> String` (QR), `connect(timeout)` / `accept(timeout)`, `sas() -> String`, `confirm(timeout)`, `state() -> String`, `reject()`, `close()`
  - `request_transfer(fd, name) -> String` (tự cấp `file_id` tăng dần), `next_request(timeout) -> IncomingInfo?`, `accept_transfer(file_id, fd)`, `reject_transfer(file_id, reason)`, `wait_result(timeout) -> CompletedInfo?`
  - shortcut: **hàm blocking + poll** thay vì `async fn`/`SessionListener`: Kotlin gọi từ executor, UI hỏi người dùng qua `next_request`/`wait_result`. Nâng cấp khi cần progress callback real-time (thêm foreign trait + `on_progress`).
- [ ] Foreign trait `SessionListener`: `on_progress(file_id, sent, total)`, `on_complete`, `on_error` — **chưa làm** (xem shortcut trên)
- [x] Errors: `FfiError` với `#[derive(thiserror::Error, uniffi::Error)]` + `flat_error`; `From<SessionError|TransferError|QrError|TransportError|SasError>`
- [x] Test desktop (`crates/vishare-ffi/session/tests.rs`): ghép nối qua payload + transfer FD, từ chối transfer, `close()` mở khóa `accept`
- [ ] Tokio worker gọi Kotlin: chỉ cần khi làm `SessionListener`

## 2. Kotlin — networking — **đã làm, chạy được trên 2 máy**

- [x] Wi-Fi Direct flow theo [`../android-networking.md`](../android-networking.md) §8:
  - A: `createGroup()` → địa chỉ A từ interface `WifiP2pGroup.getInterface()` (né anonymize)
  - B: `discoverPeers`/`connect` hoặc join-by-credentials (API 29+)
  - Broadcast `WIFI_P2P_CONNECTION_CHANGED_ACTION` với `RECEIVER_NOT_EXPORTED` (API 33+)
  - Chạy trên OPPO PLD110; Xiaomi V2217 ban đầu `createGroup`/`discoverPeers` trả `failed=0`.
    Đã thêm **join-by-credentials** (`WifiP2pConfig.Builder.setNetworkName/setPassphrase`, API 29+)
    qua action adb `CREDENTIALS` (A) + `JOIN` (B) — B vào nhóm được dù discovery trả 0 peer.
- [x] Socket handover đúng kết luận P1: `DatagramSocket` bind `(ipP2p, port)` → (nếu có) `network.bindSocket` → `detachFd()` → `Session.hostFromFd(fd, ...)`
- [x] Permissions runtime (Android 13+: `NEARBY_WIFI_DEVICES`; cũ hơn: `ACCESS_FINE_LOCATION`)

## 3. Kotlin — lifecycle & file

- [ ] FGS `foregroundServiceType="connectedDevice"` + `WifiLock` — **đã làm** (`TransferForegroundService`:
  FGS + WifiLock HIGH_PERF + partial wake lock; QUIC keep-alive 10s ở `transport/config.rs`).
  Chưa đo được P4 trên thiết bị: màn hình OPPO bị khóa + OEM freeze broadcast adb trong lúc test.
- [x] File I/O: gửi — **SAF picker** (`OpenDocument`) mở FD nguồn → `request_transfer(fd, ...)`; nhận — mở FD đích trong `files/received/` của app (sanitize tên file: basename, chặn `..`, control chars — có unit test `FileNameSanitizeTest`) → `accept_transfer(file_id, fd)`
  - shortcut: đích vẫn trong thư mục app thay Downloads chung của máy — đổi khi cần user thấy file ở app khác
- [x] FD ownership: sau `detachFd()` Kotlin không close; Rust đóng khi transfer xong

## 4. UI (MVP tối giản) — **đã làm (`TransferActivity`, chưa chạy trên máy/emulator)**

- [x] Màn hình ghép nối: nút "Nhận file" (hiện mã mời + Sao chép) / "Gửi file" (dán mã + Kết nối)
  - shortcut: mã mời dạng **text** thay QR image/scan — thêm thư viện QR + test camera khi có thiết bị
- [x] Màn hình SAS: hiện `"1234 5678"` (số lớn) + 2 nút **Khớp / Không khớp** (không có nút bỏ qua — [`../security.md`](../security.md) §6); dialog Nhận/Từ chối không dismiss bằng back/click ngoài
- [x] Dialog Accept/Reject khi có transfer đến (hiện tên file + kích thước + BLAKE3 ngắn)
- [x] Màn hình hoàn tất (digest BLAKE3 rút gọn + đường dẫn file nhận)
- [x] Progress theo file: `Session::progress()` (AtomicU64 Rust) → Kotlin poll 300ms →
  tên file + % + byte trên cả 2 máy. Verify bằng test Rust tích hợp (`progress_tests.rs`);
  chưa chụp được màn hình `%` do OEM freeze broadcast lúc chạy lại flow (đã chụp UI theme/i18n).

## 5. Acceptance (2 máy thật)

- [x] Pairing hoàn tất bằng QR + SAS giữa 2 máy Android — đã đạt (SAS khớp, confirm → Paired; chạy qua LAN do OEM chặn P2P trên Xiaomi)
- [ ] Chia sẻ file ≥ 1 GB với **mobile data + STA Wi-Fi bật**
- [x] Transfer sống qua màn hình tắt ≥ 1 phút (P4) — **đo 2026-11-29**: file 200 MB,
  tắt màn hình A lúc 18:25:15 (Asleep), hoàn tất 18:26:10, MD5 `3566de3a…eb9b` khớp 2 đầu
- [ ] Từ chối transfer → không byte nào được ghi (đã có test desktop, chưa chạy trên máy)
- [x] File nhận mở/đọc được, digest khớp — MD5 + BLAKE3 giống hệt 2 đầu
- [ ] Kết thúc phiên: đóng connection, Wi-Fi Direct group dọn sạch, FGS/WifiLock release

## Done when

- [ ] Toàn bộ acceptance trên đạt → **MVP hoàn tất**
- [ ] Không secret trong logcat ở mọi mức log
