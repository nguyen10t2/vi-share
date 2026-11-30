# Nghiên cứu: LAN riêng tốc độ cao giữa 2 điện thoại (không cần Wi-Fi ngoài)

> Mục tiêu dài hạn: **2 điện thoại trong phòng kín, không có Wi-Fi ngoài, tự tạo một
> mạng LAN riêng tốc độ cao** để truyền file. Tài liệu này tổng hợp công nghệ, so
> sánh tốc độ, app mã nguồn mở tham khảo (đã clone vào `research/`) và lộ trình.

## 1. Hiện trạng (đã làm)

App dùng **Wi-Fi Direct (P2P)**: máy A `createGroup()` làm GO, máy B
`joinByCredentials()` (ssid/pass/băng nằm trong mã mời QR). Truyền qua QUIC + TLS
trên địa chỉ `192.168.49.1` của GO. Từ v0.4.0 máy A **ép nhóm lên 5 GHz** khi máy
hỗ trợ (fallback 2.4 GHz), nên không cần Wi-Fi ngoài mà vẫn có băng thông cao.

- **Tốc độ đo được (2.4 GHz)**: ~3.6–5 MB/s (file 200 MB, màn hình tắt).
- **Giới hạn cũ**: băng **2.4 GHz** — Wi-Fi Direct 2.4 thực tế chỉ ~2.5–5 MB/s.
  Radio đã bão hòa → **song song/multi-stream 1 file không nhanh hơn**.
- **5 GHz**: nhóm hình thành ở 5765 MHz trên OPPO PLD110; đo 2 máy thật được
  **~25.6 MB/s** với file 200 MB — nhanh hơn ~5–7 lần so với 2.4 GHz.

## 2. Các công nghệ tạo LAN P2P giữa 2 điện thoại (không cần Wi-Fi ngoài)

| Công nghệ | API | Băng tần | Tốc độ tiềm năng | Ghi chú |
|---|---|---|---|---|
| **Wi-Fi Direct (P2P)** | `WifiP2pManager` (API 14+) | hệ thống chọn (2.4/5) | 2.4: 3–5 MB/s · 5: 10–20+ MB/s | Đã dùng. Băng thường do GO/hệ thống quyết. |
| **LocalOnlyHotspot** | `WifiManager.startLocalOnlyHotspot` (API 26+) | hệ thống chọn (5 nếu máy hỗ trợ) | như Wi-Fi Direct, **thường lên 5 GHz** | Tạo AP local-only (không internet). Gateway cố định `192.168.43.1`. |
| **Wi-Fi Aware** | `WifiAwareManager` (API 26+) | 2.4/5 | tương đương Wi-Fi Direct | Mesh tự tổ chức, publish/subscribe discovery. |
| **BLE / Bluetooth Classic** | `BluetoothAdapter` | 2.4 GHz | BLE: rất chậm · BT Classic: ~2–3 MB/s | Chỉ hợp **trao đổi credentials/discovery**, không hợp truyền file lớn. |

**Đòn bẩy tốc độ số 1: đưa liên kết P2P lên băng 5 GHz.** 5 GHz ít nhiễu, băng
thông cao hơn nhiều so với 2.4 GHz (real-world 2.4 GHz Direct ~3–5 MB/s; 5 GHz
có thể 10–20+ MB/s). Băng tần của nhóm P2P thường do **GO/hệ thống chọn**, app
không chắc điều khiển trực tiếp — cần kiểm tra trên máy thật.

## 3. So sánh tốc độ (tham chiếu thực tế + lý thuyết)

- **2.4 GHz Wi-Fi Direct**: ~3–5 MB/s (đã đo). Nút thắt là radio 2.4.
- **5 GHz Wi-Fi Direct / LocalOnlyHotspot**: tiềm năng 10–20+ MB/s. **Cần máy
  thật đo** vì băng tần thường do hệ thống/GO chọn, không phải app tự đặt.
- **Kết luận**: muốn nhanh hơn đáng kể thì phải đưa liên kết lên **5 GHz**.
  Multi-stream/song song *một file* không thắng được giới hạn radio.

## 4. App mã nguồn mở tham khảo (đã clone vào `research/`)

### 4.1. `localsend/localsend` (MIT) — chuẩn tham chiếu protocol/UI
- Cross-platform (Flutter), truyền qua **REST + HTTPS trên LAN, port 53317**,
  discovery bằng mDNS.
- **Hạn chế với mục tiêu của ta**: LocalSend cần các máy **cùng một mạng LAN có
  sẵn** (Wi-Fi ngoài) — nó **không tự tạo nhóm P2P**.
- **Học được**: protocol truyền gọn (REST), UI song ngữ, trạng thái gửi/nhận.

### 4.2. `IvanChanPing/bridge-share-direct` — **gần nhất với mục tiêu**
Tái tạo kiến trúc **SHAREit** ở mức wire-protocol. Có **3 biến thể kết nối**
(`Connection.Variant`): `WIFI_DIRECT`, `WIFI_AWARE`, `HOTSPOT` — chọn theo build
flavor. Truyền qua **HTTP server** (`ServerSocket` + thread pool, port 2999).

**Kỹ thuật mấu chốt học được:**
1. **`WifiManager.startLocalOnlyHotspot()`** — tạo AP local-only (không internet),
   hệ thống chọn băng (5 GHz nếu máy hỗ trợ); lấy ssid/pass từ
   `SoftApConfiguration` (API 30+) hoặc `WifiConfiguration` (29); gateway cố định
   `192.168.43.1`.
2. **Máy join**: `WifiNetworkSpecifier.Builder().setSsid().setWpa2Passphrase()` +
   `NetworkRequest` (TRANSPORT_WIFI, **remove NET_CAPABILITY_INTERNET**) +
   `ConnectivityManager.requestNetwork()` + `NetworkCallback.onAvailable(network)`
   → bind socket vào network đó (mạng không default route).
3. **BLE trao đổi credentials** (`CredsBleServer`) — đổi ssid/pass qua BLE nên
   **không cần quét QR** (chỉ chạm để kết nối).
4. **Chuỗi fallback**: Wi-Fi Aware → Wi-Fi Direct → LocalOnlyHotspot (theo
   `isSupported` của từng máy).
5. **HTTP transfer**: `ServerSocket` + thread pool, chunked — tách bạch kênh điều
   khiển (control) và kênh dữ liệu (data stream).

### 4.3. `google/nearby` — Nearby Connections
- Wi-Fi Direct + Wi-Fi Aware + BLE, qua Google Play Services. Tham chiếu kiến
  trúc, nhưng **phụ thuộc Play Services** (không tự chứa).

## 5. Kết luận kỹ thuật

- **Wi-Fi Direct** (hiện tại) đã là "tự tạo LAN không cần Wi-Fi ngoài" — chỉ
  chậm vì **2.4 GHz**.
- **Đòn bẩy lớn nhất**: đưa liên kết lên **5 GHz** (qua LocalOnlyHotspot hoặc
  ép băng nhóm P2P nếu hệ thống cho) → tiềm năng 2–4× tốc độ.
- **LocalOnlyHotspot** là phương án đáng thử nhất: API 26+, hệ thống thường chọn
  5 GHz, tách khỏi Wi-Fi Direct (fallback khi Direct chậm/thất bại — như đã gặp
  OEM chặn `createGroup`).
- **BLE** chỉ dùng để trao đổi credentials (không truyền file).

## 6. Lộ trình đề xuất (dần dần bỏ Wi-Fi ngoài)

1. ✅ **Đo băng tần nhóm P2P** — Rust/Kotlin giờ log `WifiP2pGroup.frequency` ở cả 2 phía.
2. ✅ **Ưu tiên 5 GHz** — máy A tạo nhóm bằng `WifiP2pConfig` + `GROUP_OWNER_BAND_5GHZ`
   (API 29+), fallback AUTO rồi `createGroup` mặc định. Không cần Wi-Fi ngoài.
3. ✅ **Máy B join đúng băng** — QR mang `band=5` (Rust), B đặt băng khi join,
   thất bại thì tự thử AUTO.
4. ⏸ **LocalOnlyHotspot** — chưa làm: cần 1 tap "Connect?" hệ thống + nhiều code
   joiner (`WifiNetworkSpecifier`/`bindProcessToNetwork`); chỉ thêm khi 5 GHz
   Wi-Fi Direct không đủ.
5. ⏸ **Wi-Fi Aware** — chưa làm: cần Android 8+ và hardware hỗ trợ; là fallback
   kết nối, không tăng tốc so với 5 GHz.
6. ⏸ **BLE trao đổi credentials** — chưa làm: chỉ bỏ bước quét QR, không ảnh hưởng tốc độ.
7. ✅ **Giữ QUIC + TLS + SAS** — không đổi tầng truyền.

### Đã triển khai (v0.4.0)

- **Rust** (`crates/vishare-core/pairing/qr.rs`): `LinkBand`, `GroupCredentials`,
  field `band` trong `Invitation` (`&band=2|5|6`); `InviteNetwork.group_band` qua FFI.
  Có test roundtrip + map tần số → băng.
- **Kotlin** (`P2pController`): tạo nhóm 5 GHz với SSID/pass tự sinh, fallback
  AUTO → mặc định; join theo băng trong QR (fallback AUTO); đưa **tần số thô** của
  nhóm sang Rust để Rust tự suy ra băng, Kotlin không lặp lại logic map.
- **Đo trên OPPO PLD110 (Android 16)**: nhóm hình thành ở **5765 MHz (5 GHz)**,
  QR có `&band=5`.
- **Đo 2 máy thật (OPPO GO ↔ vivo V2361A, file 200 MB)**: **~25.6 MB/s**
  (209.7 MB trong ~8.2 s), so với ~3.6–5 MB/s trên 2.4 GHz — nhanh hơn ~5–7 lần.
  BLAKE3 hai phía khớp, không đổi QUIC/TLS/SAS.


## 7. Rủi ro / tradeoff

- **Băng tần P2P thường do hệ thống/GO chọn** — app không chắc điều khiển; phải
  kiểm tra trên máy thật, có thể khác nhau giữa các OEM.
- **LocalOnlyHotspot** cần **1 tap "Connect?" trên máy joiner** (không tránh được
  với app non-privileged — `bridge-share-direct` cũng vậy).
- **Wi-Fi Aware** cần Android 8+ **và** hardware hỗ trợ.
- **Đổi protocol/kiến trúc = rủi ro** — cần test 2 máy thật mỗi bước.
- **5 GHz range ngắn hơn** 2.4 (khoảng ½) — trong phòng kín thì không sao.

## 8. Tham chiếu

- `research/localsend/` — LocalSend (MIT), protocol REST + HTTPS trên LAN.
- `research/bridge-share-direct/` — 3 biến thể P2P + HTTP transfer + BLE (gần nhất).
- `research/nearby/` — Google Nearby Connections (Wi-Fi Direct/Aware/BLE).
- Android docs: Wi-Fi Direct overview, Wi-Fi Aware overview.
