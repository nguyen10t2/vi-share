# Phase 4 — Android integration (MVP)

> Todo chi tiết. Kế hoạch: [`../implementation-plan.md`](../implementation-plan.md) §2 Phase 4.
> Tài liệu nền: [`../android-networking.md`](../android-networking.md) §8 (luồng tích hợp tối thiểu), [`../dependencies.md`](../dependencies.md) §5 (FFI). Kết luận P1–P4 phải sẵn trước.

## UI + Headless transfer MVP — ghi nhận lịch sử trên 2 máy thật (2026-11-29)

Kết quả dưới đây là quan sát lịch sử, không xác nhận các thay đổi working tree hiện tại đã được chạy lại. UI hiện có danh sách transfer, tốc độ và trạng thái lỗi; API lời mời/nhóm có thêm thông tin băng và hạn mã.

UI chính: `TransferActivity` (shell) + `ui/TransferScreen` (thuần Compose) +
`transfer/TransferViewModel` (MVVM — `StateFlow<TransferUiState>` + `TransferActions`).
Theme 3 chế độ (sáng/tối/hệ thống) + ngôn ngữ vi/en — đổi tức thì qua `ui/UiSettings`,
lưu `SharedPreferences`. Màn PoC cũ (`MainActivity`) giữ sau nút **PoC** —
**ghi nhớ: xóa nút + màn PoC khi hoàn thành v0.1.0** (chỉ giữ cho dev tới lúc đó).

**Luồng UX (không cần bấm xác nhận ở đâu):**

1. A bấm **Nhận file** → hiện **QR** (mã mời chứa cả `ssid`/`pass` nhóm P2P).
2. B bấm **Gửi file** → **Quét QR** (zxing) hoặc dán mã → tự join nhóm P2P →
   kết nối QUIC → **tự xác nhận SAS ngầm** (Rust `connect()` làm luôn) → Ready.
3. B chọn file (SAF) → gửi. A **tự nhận** (không dialog từng file) và hiện tiến độ.
4. Xong: A hiện `Download/ViShare/<tên>`, size, BLAKE3 rút gọn.

SAS vẫn hiện trên cả 2 máy để đối chiếu bằng mắt; người dùng **không phải bấm gì**.
Huỷ được bằng **Kết thúc phiên** (đóng connection + dọn file dở + dọn nhóm P2P).

Luồng headless qua `adb broadcast` (`TransferTriggerReceiver` + `TransferRunner`) vẫn
giữ để test không cần UI.

Build đã đóng **cả 2 ABI** `arm64-v8a` + `armeabi-v7a` — máy Xiaomi V2217 là 32-bit,
nếu chỉ đóng arm64 thì JNA báo `libvishare_ffi.so not found`.

Luồng Wi-Fi Direct chạy trên OPPO PLD110 (GO) nhưng `createGroup`/`discoverPeers`
bị OEM chặn trên Xiaomi V2217 → có action fallback `LAN_*` dùng Wi-Fi LAN hiện hữu.

**Lưu ý khi test bằng adb (Android 13+ / OEM Trung Quốc):**

- Phải chỉ đích danh receiver: `am broadcast -n dev.vishare.app/.transfer.TransferTriggerReceiver`,
  nếu không hệ thống chặn với lý do *Background execution not allowed*.
- OPPO đóng băng app ở nền → broadcast bị **xếp hàng** và chỉ chạy khi app được đưa lên
  foreground (`am start`). Vì vậy luôn `am start` trước khi broadcast, và coi mốc thời gian
  trong logcat là thời điểm thực thi, không phải thời điểm gửi.

```sh
# A (Xiaomi 10HD16066B0008E, 192.168.1.100) — host:
adb -s 10HD16066B0008E shell am broadcast -a dev.vishare.app.transfer.LAN_HOST \
  -n dev.vishare.app/.transfer.TransferTriggerReceiver

# Đọc dòng INVITATION=... từ logcat A, base64 hoá (payload có '&'):
adb -s 3B65AL00Z2Z00000 shell am broadcast -a dev.vishare.app.transfer.LAN_CLIENT \
  -n dev.vishare.app/.transfer.TransferTriggerReceiver --es payload_b64 "$B64"

# Đọc payload từ UI dump của A (QR + text), rồi đưa cho B (payload có '&' nên phải base64):
adb -s 3B65AL00Z2Z00000 shell am broadcast -n dev.vishare.app/.transfer.TransferTriggerReceiver \
  -a dev.vishare.app.transfer.CLIENT --es payload_b64 "$B64"

# B gửi file trong external files dir của app (headless), A tự nhận:
adb -s 3B65AL00Z2Z00000 shell am broadcast -n dev.vishare.app/.transfer.TransferTriggerReceiver \
  -a dev.vishare.app.transfer.SEND_FILE --es name big.bin
adb -s 3B65AL00Z2Z00000 shell am broadcast -n dev.vishare.app/.transfer.TransferTriggerReceiver \
  -a dev.vishare.app.transfer.CONFIRM
```

**Kết quả (2026-11-29, luồng production):** A hiện QR → B quét/paste tự join nhóm
(`DIRECT-iU-vivo Y02`) → `connect: ok SAS=6570 7905 state=Paired` **mà A không bấm gì**
(SAS khớp 2 máy) → B gửi `big.bin` 20,971,520 B → A **tự nhận**, UI hiện
`big.bin — 61%` rồi `Hoàn tất / ViShare/big.bin`. File nằm ở
`/sdcard/Download/ViShare/big.bin`, MD5 `9c9a1ab4…3b822` khớp nguồn.

shortcut: file mẫu `big.bin` được `adb push` vào external files dir cho luồng headless;
UI thật dùng SAF picker. **Mã mời (`vishare-pair.v1?...`) tự chứa `ssid`/`pass` nhóm P2P
(base64url) — máy B join-by-credentials từ payload, không hardcode credentials hay
truyền tay qua adb extra.** Progress realtime đã thấy trên máy (`big.bin — 100%`,
`209715200/209715200 B` cả 2 đầu); từ chối → file đích 0 byte.
Chưa test file ≥ 1 GB (đã test 200 MB).


## 1. `vishare-ffi` (UniFFI) — **đã xong (desktop test)**

- [x] Object `Session` (`Arc<T>`) với `#[uniffi::export]`:
  - `host_from_fd(fd, advertise_ip?, name, ssid?, pass?) -> Session` (máy A), `client(payload, name) -> Session` (máy B)
  - `invitation_payload() -> String` (QR), `invite_network() -> InviteNetwork?` (B đọc `ssid`/`pass` từ payload — Kotlin **không** parse QR)
  - `accept(timeout)` / `connect(timeout)`: chờ/thiết lập xong là **tự xác nhận SAS ngầm** → Paired (không còn `confirm()` riêng)
  - `snapshot() -> SessionState` (**một** lệnh cho UI: `phase`, `sas`, `progress`, `incoming`, `completed`, `error`; kết quả transfer bị drain)
  - `sas() -> String`, `state() -> String`, `reject()`, `close()`
  - `request_transfer(fd, name) -> String` (tự cấp `file_id` tăng dần), `next_request(timeout) -> IncomingInfo?`, `accept_transfer(file_id, fd)`, `reject_transfer(file_id, reason)`, `wait_result(timeout) -> CompletedInfo?`
  - shortcut: **hàm blocking + poll** thay vì `async fn`/`SessionListener`: Kotlin gọi từ executor, UI poll `snapshot()` 300 ms. Nâng cấp khi cần callback đẩy (thêm foreign trait + `on_progress`).
- [ ] Foreign trait `SessionListener`: `on_progress(file_id, sent, total)`, `on_complete`, `on_error` — **chưa làm** (xem shortcut trên)
- [x] Errors: `FfiError` với `#[derive(thiserror::Error, uniffi::Error)]` + `flat_error`; `From<SessionError|TransferError|QrError|TransportError|SasError>`
- [x] Test desktop (`crates/vishare-ffi/session/tests.rs`, `session/progress_tests.rs`): ghép nối qua payload + transfer FD, từ chối transfer, `close()` mở khóa `accept`, `invite_network()` trả đúng ssid/pass, `snapshot()` gánh đủ hợp đồng UI (file đến → accept → progress → completed)
- [ ] Tokio worker gọi Kotlin: chỉ cần khi làm `SessionListener`

## 2. Kotlin — networking — **đã làm, chạy được trên 2 máy**

- [x] Wi-Fi Direct flow theo [`../android-networking.md`](../android-networking.md) §8:
  - A: `createGroup()` → địa chỉ A từ interface `WifiP2pGroup.getInterface()` (né anonymize)
  - B: `discoverPeers`/`connect` hoặc join-by-credentials (API 29+)
  - Broadcast `WIFI_P2P_CONNECTION_CHANGED_ACTION` với `RECEIVER_NOT_EXPORTED` (API 33+)
  - Chạy trên OPPO PLD110; Xiaomi V2217 ban đầu `createGroup`/`discoverPeers` trả `failed=0`.
    Đã thêm **join-by-credentials** (`WifiP2pConfig.Builder.setNetworkName/setPassphrase`, API 29+)
    với `ssid`/`pass` lấy từ payload QR — B vào nhóm được dù discovery trả 0 peer.
  - **Sửa lỗi đua (2026-11-29):** `onConnected` trước đây chỉ được gọi từ một
    `requestConnectionInfo()` chạy ngay sau `connect()` — lúc đó nhóm chưa hình thành nên
    `groupFormed=false` và callback không bao giờ chạy (B "join" xong mà không kết nối).
    Giờ tín hiệu duy nhất là broadcast `WIFI_P2P_CONNECTION_CHANGED_ACTION` với
    `groupFormed=true`; `TransferRunner` chỉ coi đó là tín hiệu khi `role == client`
    (máy A nhận nhóm qua `onGroupFormed`).
- [x] Socket handover: host bind `(ipP2p, port)`, client auto-bind; thử `network.bindSocket` nếu có Network → `detachFd()` dup, đóng socket Java gốc → Rust sở hữu FD
- [x] Permissions runtime (Android 13+: `NEARBY_WIFI_DEVICES`; cũ hơn: `ACCESS_FINE_LOCATION`)

## 3. Kotlin — lifecycle & file

- [x] FGS `foregroundServiceType="connectedDevice"` + `WifiLock` — **đã làm** (`TransferForegroundService`:
  FGS + WifiLock HIGH_PERF + partial wake lock; QUIC keep-alive 10s ở `transport/config.rs`).
  Đo P4 một phần trên thiết bị: xem mục 5 (200 MB, màn hình tắt 55 giây, MD5 khớp).
- [x] File I/O: gửi — **SAF picker** (`OpenDocument`) mở FD nguồn → `request_transfer(fd, ...)`;
  nhận — **`Download/ViShare/`** (thư mục công khai, mở được từ app Files/Downloads):
  Android 10+ dùng `MediaStore.Downloads` + `RELATIVE_PATH` + `IS_PENDING` (chốt `IS_PENDING=0`
  khi xong, xoá row nếu huỷ giữa chừng); API 26–28 ghi thẳng bằng `File` (cần
  `WRITE_EXTERNAL_STORAGE maxSdk=28`). Tên file sanitize: basename, chặn `..`, control chars
  — có unit test `FileNameSanitizeTest`.
- [x] FD ownership: sau `detachFd()` Kotlin không close; Rust đóng khi transfer xong

## 4. UI (MVP tối giản) — **đã làm, chạy trên 2 máy thật**

- [x] Màn hình ghép nối: **QR ảnh** (zxing `QRCodeWriter`) + mã text copy/dán (dự phòng);
  máy B có **Quét QR** (`ScanContract`/`ScanOptions`) hoặc dán mã + Kết nối
- [x] SAS hiện trên cả 2 máy để đối chiếu, **không có nút Khớp/Không khớp** — Rust tự
  xác nhận trong `accept()`/`connect()`; huỷ bằng **Kết thúc phiên**
- [x] File đến: **tự nhận** (không dialog chặn), UI hiện `Đang nhận: <tên>` rồi thanh tiến độ.
  Ghi vào `Download/ViShare/`; huỷ giữa chừng thì xoá file dở
- [x] Màn hình hoàn tất (đường dẫn + size + BLAKE3 rút gọn)
- [x] Progress theo file: `Session::progress()` (AtomicU64 Rust) → `snapshot()` →
  Kotlin poll 300 ms → tên file + % + byte trên cả 2 máy. Đã thấy trên máy:
  `big.bin — 61%`, `đã gửi 12837740/20971520 B`

## 5. Acceptance (2 máy thật)

- [x] Pairing hoàn tất bằng QR + SAS giữa 2 máy Android — **đạt 2026-11-29 trên P2P thật**
  (B join-by-credentials từ payload, SAS khớp `6570 7905`, Paired không cần bấm gì)
- [ ] Chia sẻ file ≥ 1 GB với **mobile data + STA Wi-Fi bật**
- [ ] Transfer sống qua màn hình tắt ≥ 1 phút (P4) — **đo 2026-11-29**: file 200 MB,
  tắt màn hình A lúc 18:25:15 (Asleep), hoàn tất 18:26:10 (55 giây), MD5 `3566de3a…eb9b` khớp 2 đầu; chưa đủ ≥ 1 phút
- [ ] Từ chối transfer → không byte nào được ghi (đã có test desktop, chưa chạy trên máy)
- [x] File nhận mở/đọc được, digest khớp — MD5 + BLAKE3 giống hệt 2 đầu
  (`Download/ViShare/big.bin`, 20,971,520 B, MD5 `9c9a1ab4…3b822`)
- [x] Kết thúc phiên: đóng connection, xoá file dở, dọn Wi-Fi Direct group, FGS/WifiLock release

## Done when

- [ ] Toàn bộ acceptance trên đạt → **MVP hoàn tất**
- [ ] Không secret trong logcat ở mọi mức log — hiện `TransferRunner` log invitation (gồm nonce và có thể passphrase) và SAS.
