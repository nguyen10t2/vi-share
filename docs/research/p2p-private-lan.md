# Nghiên cứu: LAN riêng tốc độ cao giữa 2 điện thoại (không cần Wi-Fi ngoài)

> Mục tiêu dài hạn: **2 điện thoại trong phòng kín, không có Wi-Fi ngoài, tự tạo một
> mạng LAN riêng tốc độ cao** để truyền file. Tài liệu này tổng hợp công nghệ, so
> sánh tốc độ, app mã nguồn mở tham khảo (đã clone vào `research/`) và lộ trình.

## 1. Hiện trạng (đã làm)

App dùng **Wi-Fi Direct (P2P)**: máy A `createGroup()` làm GO, máy B
`joinByCredentials()` (ssid/pass/băng nằm trong mã mời QR). Truyền qua QUIC + TLS
tới địa chỉ GO lấy lúc chạy, không phải IP cố định. Máy A yêu cầu 5 GHz trên
API 29+, thất bại thử AUTO rồi cấu hình mặc định; băng thực tế phụ thuộc hệ thống.

- **Tốc độ đo được (2.4 GHz)**: ~3.6–5 MB/s (file 200 MB, màn hình tắt).
- **Quan sát cũ**: trong phép đo đó, 2.4 GHz đạt ~3.6–5 MB/s; chưa đủ dữ liệu để khẳng định radio luôn là nút thắt hay multi-stream không có ích trên mọi thiết bị.
- **5 GHz**: nhóm hình thành ở 5765 MHz trên OPPO PLD110; đo 2 máy thật được
  **~25.6 MB/s** với file 200 MB — nhanh hơn ~5–7 lần so với 2.4 GHz.

## 2. Các công nghệ tạo LAN P2P giữa 2 điện thoại (không cần Wi-Fi ngoài)

| Công nghệ | API | Băng tần | Tốc độ tiềm năng | Ghi chú |
|---|---|---|---|---|
| **Wi-Fi Direct (P2P)** | `WifiP2pManager` (API 14+) | hệ thống chọn (2.4/5) | 2.4: 3–5 MB/s · 5: 10–20+ MB/s | Đã dùng. Băng thường do GO/hệ thống quyết. |
| **LocalOnlyHotspot** | `WifiManager.startLocalOnlyHotspot` (API 26+) | hệ thống chọn; không bảo đảm 5 GHz | chưa đo trong dự án | AP local-only, không internet; không có gateway IP cố định theo hợp đồng API. |
| **Wi-Fi Aware** | `WifiAwareManager` (API 26+) | phụ thuộc thiết bị | chưa đo trong dự án | Publish/subscribe discovery và kết nối trực tiếp; cần phần cứng hỗ trợ. |
| **BLE / Bluetooth Classic** | `BluetoothAdapter` | 2.4 GHz | BLE: rất chậm · BT Classic: ~2–3 MB/s | Chỉ hợp **trao đổi credentials/discovery**, không hợp truyền file lớn. |

**5 GHz là hướng đáng thử**, dựa trên phép đo của dự án; không bảo đảm ít nhiễu
hay nhanh hơn trong mọi môi trường. App có thể yêu cầu băng P2P từ API 29 nhưng
cần kiểm tra băng và thông lượng thực tế trên máy thật.

## 3. So sánh tốc độ (tham chiếu thực tế + lý thuyết)

- **2.4 GHz Wi-Fi Direct**: ~3–5 MB/s trong phép đo đã ghi nhận; chưa xác định chắc chắn nút thắt.
- **5 GHz Wi-Fi Direct**: ~25.6 MB/s trong phép đo nêu trên, không phải bảo đảm
  trên thiết bị khác. **LocalOnlyHotspot** chưa đo, băng và tốc độ chưa biết.
- **Kết luận**: thử 5 GHz là hướng có triển vọng, không bảo đảm nhanh hơn; thông
  lượng còn phụ thuộc chipset, kênh, nhiễu, khoảng cách và I/O. Multi-stream không
  vượt giới hạn radio khi radio thực sự là nút thắt.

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
   hệ thống chọn băng; lấy cấu hình từ reservation bằng `getSoftApConfiguration()`
   (API 30+) hoặc `getWifiConfiguration()` (API 26–29, có thể null). Các giá trị
   như `192.168.43.1` không phải cam kết API; xem §5.1.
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

- **Wi-Fi Direct** đã tạo LAN không cần Wi-Fi ngoài; phép đo 5 GHz hiện tại đã
  vượt phép đo 2.4 GHz, nhưng không chứng minh kết quả tương tự trên mọi máy.
- **LocalOnlyHotspot** là phương án fallback đáng thử khi P2P thất bại, không
  phải cách bảo đảm có 5 GHz hay tốc độ cao hơn; còn thiếu cơ chế tìm host (§5.1).
- **BLE** chỉ dùng để trao đổi credentials (không truyền file).

### 5.1. Lấy địa chỉ host thực tế: API và tính khả thi

**Không hardcode IP**: `192.168.49.1` (P2P) và `192.168.43.1` (hotspot) chỉ
là các giá trị có thể gặp, không phải hợp đồng SDK hoặc bằng chứng cho mọi OEM,
phiên Android hay phiên kết nối. Địa chỉ, interface và route có thể thay đổi.

**Wi-Fi Direct — [API + đối chiếu mã]**

1. `createGroup()` tạo GO; `connect()`/`createGroup()` có callback bất đồng bộ,
   `onSuccess` chỉ xác nhận khởi động thao tác. Sau thay đổi kết nối, gọi
   `requestConnectionInfo()` và kiểm tra `groupFormed`, `isGroupOwner`. Broadcast
   không sticky từ Android 10: khi đăng ký muộn cần chủ động hỏi trạng thái [1].
2. Ở **client P2P**, `WifiP2pInfo.groupOwnerAddress` là địa chỉ GO do framework
   cung cấp, dùng làm ứng viên đích sau khi nhóm hình thành [2]. Ở **GO**, chính
   trường này bị ẩn danh nếu không có `LOCAL_MAC_ADDRESS` [2]; app thường không
   nên dựa vào quyền đặc biệt đó hay coi một giá trị khác null là địa chỉ thật.
3. Ở GO, hướng khả thi là `requestGroupInfo()` → `WifiP2pGroup.getInterface()` →
   `NetworkInterface.getByName()` → địa chỉ IPv4 thực của interface đó. Đây là
   đề xuất, không phải bảo đảm interface/address sẽ nhìn thấy hoặc sẵn sàng ngay:
   loại địa chỉ wildcard, loopback, link-local không phù hợp; xử lý null, nhiều
   địa chỉ và chờ/thử lại có giới hạn trước khi báo lỗi. Kiểm tra bind thành công;
   không quảng bá `0.0.0.0` (chỉ là wildcard). `LinkProperties` chỉ dùng được nếu
   tìm thấy đúng `Network`, không mặc định P2P có `Network` công khai tương ứng.
4. `P2pController.refreshP2pAddress()` hiện ưu tiên `info.groupOwnerAddress` ở GO
   và chỉ fallback sang IPv4 interface khi **null**, không kiểm tra địa chỉ ẩn danh;
   `TransferRunner.hostSession()` dùng địa chỉ đó để bind và tạo phiên. Đây là
   rủi ro thực tế theo hợp đồng API, chưa được sửa trong nghiên cứu này. Callback
   `onConnected` còn có thể chạy trước khi `requestGroupInfo` hoàn tất. Client
   lưu GO vào `targetAddress`; cần đối chiếu luồng QR thực tế khi thay đổi thiết kế.

**LocalOnlyHotspot — [API + đề xuất chưa kiểm chứng thiết bị]**

1. Host gọi `startLocalOnlyHotspot()` (API 26+); `onStarted` trả reservation chứa
   cấu hình kết nối, **không phải API trả IP host** [3][4]. API 26–29 dùng
   `getWifiConfiguration()` (có thể null), API 30+ dùng `getSoftApConfiguration()`.
   Giữ reservation, xử lý `onFailed`/`onStopped`, gọi `close()` khi xong. Hotspot
   có thể chia sẻ với app khác hoặc bị dừng; giữ TLS và xác thực peer.
2. Joiner Android 10+ dùng `WifiNetworkSpecifier` + `requestNetwork()` cho mạng
   local-only, theo dõi `onAvailable`, `onLinkPropertiesChanged`, `onLost` và
   `onUnavailable`; bind socket vào đúng `Network` thay vì đổi route toàn process
   nếu có thể [5]. Lần đầu kết nối peer mới cần người dùng chọn/chấp thuận; không
   khẳng định luôn có đúng một tap. API 26–28 **không có** `WifiNetworkSpecifier`:
   cần nghiên cứu luồng join riêng hoặc yêu cầu người dùng kết nối thủ công.
3. Từ `LinkProperties` của **network joiner**, `getRoutes()`/`RouteInfo.getGateway()`
   có thể cho ứng viên gateway; `getDhcpServerAddress()` (API 30+) có thể null [6].
   Gateway, DHCP server và host ứng dụng **không được API bảo đảm là cùng IP**;
   local-only cũng có thể không có default route. Không dùng `linkAddresses` của
   joiner làm IP host, không dùng DHCP/gateway làm sự thật nếu chưa xác thực.
4. Phương án cần PoC: host bind wildcard để nhận trên AP, joiner khám phá endpoint
   qua NSD/mDNS trên đúng network, hoặc host gửi IP thực qua kênh ngoài băng sau
   khi xác định đúng interface. Không suy đoán tên `wlan0`/`ap0`; reservation không
   định danh interface, còn liệt kê interface có thể bị hạn chế hoặc mơ hồ. Khám phá
   phải kèm cổng và xác thực TLS/SAS; wildcard không được đưa vào QR. Nếu không
   xác định/xác thực được endpoint thì báo lỗi, không fallback IP cố định. Chưa có
   bằng chứng NSD multicast hoạt động trên mọi OEM hoặc host nhìn thấy interface AP.

**Quyền và vòng đời:** P2P cần `ACCESS_WIFI_STATE`, `CHANGE_WIFI_STATE`, `INTERNET`
cho socket; target API 33+ cần runtime `NEARBY_WIFI_DEVICES`, phiên cũ cần
`ACCESS_FINE_LOCATION`; một số thao tác discovery còn cần bật Location Mode [1].
Hotspot cần `CHANGE_WIFI_STATE` và `NEARBY_WIFI_DEVICES` khi target 33+, hoặc
`ACCESS_FINE_LOCATION` khi target cũ [3]. Cần xét điều kiện quyền theo từng API,
phiên OS/target và trường hợp không dùng `neverForLocation`, không chỉ theo API
level của thiết bị.

**Kiểm chứng đề xuất:** trên ít nhất hai OEM và các phiên Android hỗ trợ, ghi IP
GO thực so với IP client thấy, interface và thời điểm xuất hiện; test IP null/ẩn
danh, group tạo lại, STA/mobile data đồng thời và mất kết nối. Với hotspot kiểm
tra join API 26–28/29+, route/DHCP có và không có, khả năng NSD và bind UDP/QUIC,
chuyển mạng, từ chối quyền/chấp thuận, teardown và xung đột tethering. Các bước
này chưa được chạy trong lần nghiên cứu này.

## 6. Lộ trình đề xuất (dần dần bỏ Wi-Fi ngoài)

1. ✅ **Đo băng tần nhóm P2P** — Rust/Kotlin giờ log `WifiP2pGroup.frequency` ở cả 2 phía.
2. ✅ **Ưu tiên 5 GHz** — máy A tạo nhóm bằng `WifiP2pConfig` + `GROUP_OWNER_BAND_5GHZ`
   (API 29+), fallback AUTO rồi `createGroup` mặc định. Không cần Wi-Fi ngoài.
3. ✅ **Máy B join đúng băng** — QR mang `band=5` (Rust), B đặt băng khi join,
   thất bại thì tự thử AUTO.
4. ⏸ **LocalOnlyHotspot** — chưa làm: cần luồng chấp thuận/join, bind đúng network
   và khám phá IP host (§5.1); cân nhắc khi P2P không đáp ứng.
5. ⏸ **Wi-Fi Aware** — chưa làm: cần Android 8+ và hardware hỗ trợ; tốc độ so
   với P2P 5 GHz chưa được kiểm chứng.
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

### Thử tối ưu 2026-12-01 (OPPO PLD110 ↔ vivo V2361A, API 36, 200 MiB)

Harness adb headless (`TransferTriggerReceiver` + `big200.bin`), 3 vòng/điều kiện,
đo từ `send begin` tới `send result` bằng log epoch; BLAKE3 khớp mọi vòng.

| Cấu hình | MB/s | Median |
|---|---|---|
| GO tự chọn kênh (5180–5805 MHz), chunk 256 KiB | 9.92 / 10.55 / 9.57 | 9.92 |
| GO tự chọn kênh, chunk 1 MiB | 10.94 / 5.77 / 8.68 | 8.68 |
| Ép GO = kênh STA 5765 MHz (hardcode), chunk 256 KiB | 25.31 / 25.50 / 25.31 | **25.31** |
| Tự đọc kênh STA qua `WifiManager`, chunk 256 KiB | 25.22 / 26.31 (2 vòng) | 25.77 |

- **Nguyên nhân là kênh, không phải buffer hay log**: STA của cả hai máy nằm ở
  5765 MHz. Khi GO tự chọn 5180/5220/5240/5805 MHz, máy phải chạy hai băng cùng
  lúc → ~9.9 MB/s. Ép GO đúng 5765 MHz → ~25.3 MB/s, ổn định 3/3. Vòng nhanh nhất
  trước đó (26,45 MB/s) chính là bản có thêm log tạm → log không phải nút thắt.
- **6 GHz**: `GROUP_OWNER_BAND_6GHZ` (giá trị 3) trả `failed=0` trên cả hai máy →
  giữ fallback (gần như không tốn chi phí, tự dùng trên máy hỗ trợ sau này).
- **Buffer 1 MiB** không cải thiện → giữ 256 KiB. **Flush / allocation / concurrency /
  flow-control** giữ nguyên (xem §6; cửa sổ quinn đã dư so với BDP ở 25 MB/s).
- **Lưu ý API**: `setGroupOperatingFrequency` và `setGroupOperatingBand` loại trừ
  nhau (`IllegalStateException` nếu set cả hai). Ép kênh thất bại → fallback
  band 5 GHz → AUTO → `createGroup` mặc định. Kênh STA chỉ lấy khi nằm trong 5 GHz.

## 7. Rủi ro / tradeoff

- **Băng tần P2P thường do hệ thống/GO chọn** — app không chắc điều khiển; phải
  kiểm tra trên máy thật, có thể khác nhau giữa các OEM.
- **LocalOnlyHotspot**: join bằng network request cần người dùng chấp thuận lần
  đầu với peer mới; UI và các lần sau phụ thuộc hệ thống [5].
- **Wi-Fi Aware** cần Android 8+ **và** hardware hỗ trợ.
- **Đổi protocol/kiến trúc = rủi ro** — cần test 2 máy thật mỗi bước.
- **5 GHz** có thể suy hao qua vật cản nhiều hơn 2.4 GHz; phạm vi thực tế cần đo.

## 8. Tham chiếu

- `research/localsend/` — LocalSend (MIT), protocol REST + HTTPS trên LAN.
- `research/bridge-share-direct/` — 3 biến thể P2P + HTTP transfer + BLE (gần nhất).
- `research/nearby/` — Google Nearby Connections (Wi-Fi Direct/Aware/BLE).
- [1] [Android: Create P2P connections with Wi-Fi Direct](https://developer.android.com/develop/connectivity/wifi/wifi-direct) — quyền, broadcast và callback.
- [2] [Android: `WifiP2pManager`](https://developer.android.com/reference/android/net/wifi/p2p/WifiP2pManager) — `groupOwnerAddress` và ẩn danh tại GO.
- [3] [Android: `WifiManager.startLocalOnlyHotspot`](https://developer.android.com/reference/android/net/wifi/WifiManager#startLocalOnlyHotspot(android.net.wifi.WifiManager.LocalOnlyHotspotCallback,%20android.os.Handler)) — quyền, vòng đời, chia sẻ và lỗi.
- [4] [Android: `LocalOnlyHotspotReservation`](https://developer.android.com/reference/android/net/wifi/WifiManager.LocalOnlyHotspotReservation) — cấu hình, phiên API và `close()`.
- [5] [Android: Wi-Fi infrastructure overview](https://developer.android.com/develop/connectivity/wifi/wifi-infrastructure) — network request và chấp thuận.
- [6] [Android: `LinkProperties`](https://developer.android.com/reference/android/net/LinkProperties) — route, link address và DHCP server có thể null.
