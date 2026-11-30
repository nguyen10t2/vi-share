# Android Networking Integration — ViShare

> Trạng thái: nghiên cứu ban đầu, bổ sung bằng chứng P1–P3 và triển khai Android; P4 mới có một lần đo screen-off, chưa hoàn tất ma trận. Các phương án `[Recommendation]` không mặc nhiên là tính năng đã triển khai.
> Ngày: 2026-11-21. Nguồn: developer.android.com, AOSP (android.googlesource.com), kernel source, docs.rs.
> Quy ước: **[Fact]** kiểm chứng nguồn chính thức · **[Assumption]** hợp lý nhưng chưa kiểm chứng thực địa · **[Recommendation]** đề xuất thiết kế.
> **Điểm quan trọng:** định tuyến phụ thuộc thiết bị và cấu hình; P1 ghi nhận UDP client auto-bind đi qua P2P có điều kiện, không chứng minh mọi thiết bị. `WifiP2pNetworkSpecifier` không tồn tại (§2).

---

## 1. Wi-Fi Direct (Wi-Fi P2P) Integration

### 1.1 Phân vai

**[Recommendation]** Device A (host pairing) = **Group Owner tự trị**: A gọi `createGroup()` — không cần GO negotiation, A chắc chắn là GO, IP xác định. B tham gia với vai trò client.

```text
A: WifiP2pManager.initialize → createGroup()          → A là GO (autonomous group)
B: discoverPeers → connect(WifiP2pConfig(deviceAddress))
   (hoặc join-by-credentials nếu đã biết SSID+passphrase — API 29+, §1.3)
```

### 1.2 API cốt lõi — [Fact]

| API | Level | Ghi chú |
|---|---|---|
| `WifiP2pManager.initialize(Context, Looper, ChannelListener)` | 14 | Cần `ACCESS_WIFI_STATE` + `CHANGE_WIFI_STATE` |
| `createGroup(Channel[, WifiP2pConfig], ActionListener)` | 14 | Autonomous group — thiết bị gọi **trở thành GO**, không negotiation |
| `discoverPeers(Channel, ActionListener)` | 14 | Discovery dừng khi connect/group formed |
| `connect(Channel, WifiP2pConfig, ActionListener)` | 14 | Có GO negotiation — outcome phụ thuộc `groupOwnerIntent` hai bên |
| `WIFI_P2P_CONNECTION_CHANGED_ACTION` | 14 | Broadcast chứa `EXTRA_WIFI_P2P_INFO`, `EXTRA_WIFI_P2P_GROUP` |
| `requestConnectionInfo(Channel, …)` → `WifiP2pInfo` | 14 | `groupFormed`, `groupOwnerAddress`, `isGroupOwner` |
| `requestGroupInfo(Channel, …)` → `WifiP2pGroup` | 14 | `getInterface()` (vd `p2p-p2p0-0`), passphrase, clients |
| `WifiP2pConfig.Builder` (`setNetworkName`, `setPassphrase`, `setDeviceAddress`, `enablePersistentMode`) | 29 | Join-by-credentials, bỏ qua discovery; `setPassphrase` 8–63 ASCII |
| `WifiP2pConfig.groupOwnerIntent` (0–15, AUTO) | 14 | Chỉ ảnh hưởng khi dùng `connect()` |

### 1.3 Địa chỉ IP — hai cảnh báo [Fact]

1. **GO IP `192.168.49.1`** từng được quan sát trên một số thiết bị; không phải hợp đồng của Android SDK. Không dựa vào địa chỉ hoặc dải DHCP cố định: xác định địa chỉ thực lúc chạy (dưới).
2. **`WifiP2pInfo.groupOwnerAddress` bị anonymize (địa chỉ toàn số 0) trên chính máy GO** nếu không có quyền `LOCAL_MAC_ADDRESS` (quyền không cấp cho app thường — docs của `WifiP2pManager` nêu rõ; AOSP xử lý bằng cách "avoid a crash" với địa chỉ zeroes).
   - **[Recommendation]** Máy GO (A): lấy địa chỉ của mình từ `NetworkInterface`/`LinkProperties` của interface `WifiP2pGroup.getInterface()` — **không** dùng `groupOwnerAddress`. Địa chỉ này là giá trị `addr` trong QR.
   - Máy client (B): dùng `groupOwnerAddress` bình thường.

### 1.4 Nhóm persistent — [Fact]

`enablePersistentMode(true)` (API 29) lưu group config; `WifiP2pGroup.NETWORK_ID_PERSISTENT/TEMPORARY` (API 30), `WifiP2pConfig.getNetworkId()` (API 30) để rejoin nhóm đã lưu. **[Recommendation]** MVP: nhóm **không persistent** (mặc định) — mỗi phiên pairing tạo group mới, dọn sạch khi xong (khớp nguyên tắc "không trusted device lâu dài").

---

## 2. Lấy `Network` handle — phát hiện quan trọng

### 2.1 Route "hiện đại" KHÔNG tồn tại — [Fact]

Nhiều tài liệu cộng đồng nhắc `WifiP2pNetworkSpecifier` + `ConnectivityManager.requestNetwork()` cho Wi-Fi Direct. **Kiểm chứng 2026-11:**

- `android.net.NetworkSpecifier` chỉ có đúng các subclass công khai: `EthernetNetworkSpecifier`, `L2capNetworkSpecifier`, `TelephonyNetworkSpecifier`, `WifiAwareNetworkSpecifier`, `WifiNetworkSpecifier` ([docs](https://developer.android.com/reference/android/net/NetworkSpecifier)).
- `WifiP2pNetworkSpecifier` **404** trên docs và không tồn tại trong AOSP (`android.net.wifi.p2p` không có specifier class).
- `WifiNetworkSpecifier` (API 29) là cho **STA local-only concurrency**, không phải Wi-Fi Direct.
- `WifiP2pManager` **không có** `requestNetwork` (đã kiểm toàn bộ method list + AOSP source).

**[Recommendation]** Thiết kế nào tham chiếu `WifiP2pNetworkSpecifier` là lỗi — bỏ ngay. Chỉ có route truyền thống: broadcast + `requestConnectionInfo`/`requestGroupInfo`.

### 2.2 P2P có hiện trong `ConnectivityManager.getAllNetworks()` không? — [Assumption, BẮT BUỘC PoC]

**[Fact — Phase 0 thực địa]** OPPO Android 16/API36 và Xiaomi Android 13/API33:
- `p2p0` tồn tại và UP; OPPO GO `192.168.49.1`, Xiaomi client `192.168.49.185`.
- `getAllNetworks()` trên app test không trả P2P `Network`; chỉ thấy mạng WLAN/cellular.
- Route Xiaomi tới GO đi qua `p2p0` bảng 97.

**[Fact — kết quả echo P1 cập nhật]** Test echo 20 gói:
- Với mobile data + STA Wi-Fi: unbound socket echo 12/20; bind địa chỉ P2P echo 0/20.
- Với mobile data tắt: unbound socket echo 17/20; bind địa chỉ P2P echo 0/20.
- Cả hai đều không tìm thấy P2P `Network` trong `getAllNetworks()`, nên `Network.bindSocket` không khả dụng.
- Kết luận hiện tại: P2P UDP đi qua route local table97 với socket không bind địa chỉ; binding địa chỉ P2P trên hai thiết bị này làm traffic fail. Cần giữ phương án này như chốt thử nghiệm, không gọi là "100% packet-loss-free".

**[Fact — AOSP]** Khi group formed, `WifiP2pServiceImpl` gọi `netd.addInterfaceToLocalNetwork(ifname, routes)` — tức là P2P được lập trình vào **"local network" (bảng định tuyến 97)**, không phải default network. `WifiP2pServiceImpl` **không đăng ký `NetworkAgent`** (đã kiểm AOSP main + android-12/13), mà `ConnectivityService` chỉ theo dõi network có agent.

→ **[Assumption]** P2P **có thể không** xuất hiện trong `getAllNetworks()`. Việc có một `Network` object cho P2P là **không đảm bảo** trên mọi thiết bị/phiên bản.

**[Recommendation]** PoC phải in ra `allNetworks.map { getLinkProperties(it).interfaceName }` trên từng thiết bị mục tiêu:

- Nếu tồn tại network có `LinkProperties.interfaceName == WifiP2pGroup.getInterface()` → dùng `network.bindSocket(...)` — chính xác, ưu tiên.
- Nếu không → host bind địa chỉ P2P để nhận, client auto-bind và dựa vào local-network routing (§5); kết quả egress chỉ được xác nhận có điều kiện trên máy P1.

Đối sánh khoá: `WifiP2pGroup.getInterface()` vs `ConnectivityManager.getLinkProperties(network).interfaceName`. **Không** lọc bằng `TRANSPORT_WIFI` (không đáng tin cho P2P).

---

## 3. Socket-to-Network Binding

### 3.1 `Network.bindSocket` — [Fact]

| Signature | API | Ràng buộc |
|---|---|---|
| `bindSocket(Socket)` | 21 | Socket chưa được `connect()` |
| `bindSocket(DatagramSocket)` | **22** | Chưa `connect()` |
| `bindSocket(FileDescriptor)` | **23** | Chưa `connect()` |

- **Không có** `bindSocket(DatagramChannel)` — overload `FileDescriptor` dùng cho NIO.
- `getSocketFactory()` (API 21): chỉ tạo stream socket, không retrofit socket cũ — **không** dùng cho Quinn. [Fact]
- `ConnectivityManager.bindProcessToNetwork(Network)` (API 23): ảnh hưởng toàn process — không chọn (quá rộng).

**[Fact — AOSP]** `Network.bindSocket(FileDescriptor)` hoạt động bằng cách **đóng dấu fwmark** (netId) lên socket qua `NetworkUtils.bindSocketToNetwork(fd, netId)`. Fwmark là property của socket/file → **sống sót khi chuyển fd sang Rust**. Lý do ràng buộc "chưa connect()": kernel không cập nhật routing của UDP socket đã connect khi mark đổi. Quinn chỉ dùng `send_to` (không `connect()` socket) → thỏa mãn.

**[Recommendation]** Bind **trước** khi có traffic và trước khi bàn giao cho Quinn — deterministic, không khác biệt hành vi sau đó.

### 3.2 `SO_BINDTODEVICE` từ native code — fallback, không phải đường chính

- **[Fact]** Kernel ≤ 5.4: `SO_BINDTODEVICE` đòi `CAP_NET_RAW` → `-EPERM` với app UID (kiểm `net/core/sock.c` v5.4).
- **[Fact]** Kernel ≥ 5.7: chỉ đòi `CAP_NET_RAW` nếu socket **đã** bind thiết bị khác; bind socket mới vào thiết bị là không đặc quyền. Android kernel trải 4.x–6.x → **phụ thuộc thiết bị**.
- **[Assumption]** SELinux `setopt` posture với untrusted app chưa kiểm triệt để.

**[Recommendation]** `socket2::bind_device(ifname)` chỉ là **fallback** sau khi probe `setsockopt` thất bại. Không phải contract chính: bypass network accounting của Android và phụ thuộc kernel.

---

## 4. Truyền UDP socket / FD từ Kotlin sang Quinn

### 4.1 Quinn BYO socket — [Fact]

```text
quinn::Endpoint::new(
    config: EndpointConfig,
    server_config: Option<ServerConfig>,      // Some(A) / None(B)
    socket: std::net::UdpSocket,              // socket từ fd
    runtime: Arc<dyn Runtime>,                // quinn::default_runtime().unwrap()
) -> Result<Endpoint>                          // "arbitrary configuration and socket"
```

**[Fact]** `Endpoint::new` là API chính thức cho socket tùy chỉnh — **không** cần `AsyncUdpSocket`, không fork Quinn. (`Endpoint::new_with_abstract_socket` chỉ cho trường hợp socket abstract.)

### 4.2 Luồng bàn giao — host và PoC

`Session` Android hiện bàn giao socket host từ Kotlin; client `Session` tạo endpoint trong Rust. PoC smoke còn có client socket Kotlin auto-bind.

```text
Kotlin:
  s = serverSocket(p2pLocalAddr, port) // host; client dùng DatagramSocket() auto-bind
  // Nếu tìm được Network, thử bindSocket trên PFD dup rồi đóng PFD đó.
  fd = ParcelFileDescriptor.fromDatagramSocket(s).detachFd()
  s.close() // đóng fd Java gốc; Rust sở hữu dup riêng
  core.startEndpoint(fd: Int, ...)                                          // qua UniFFI (fd = i32 thuần)

Rust:
  let socket = unsafe { std::net::UdpSocket::from_raw_fd(fd) };             // std::os::fd::FromRawFd
  let endpoint = quinn::Endpoint::new(EndpointConfig::default(), server_config, socket, runtime)?;
```

- **[Fact]** fwmark sống sót qua `detachFd` → binding trước đó vẫn hiệu lực trong Rust.
- Các phương án khác: (b) socket sinh trong Rust + `SO_BINDTODEVICE` — chỉ fallback (§3.2); (c) `DatagramChannel` — thêm indirection vô ích.
- Ownership: fd thuộc về Rust sau `detachFd()`; Rust đóng khi `Endpoint` drop.

### 4.3 Địa chỉ bind

Host bind `(IP P2P, port)` để nhận; client dùng socket auto-bind, không bind IP P2P tường minh vì P1 ghi nhận cách đó không hoạt động cho egress. Bind địa chỉ không đồng nghĩa chọn network routing. Port host ghi vào QR.

---

## 5. Routing pitfall — vì sao phải bind tường minh

**[Fact]** Cơ chế của Android:

1. Socket của app bị libnetd_client đóng dấu fwmark = **default network** (mobile data hoặc STA Wi-Fi) — không bao giờ là P2P local network.
2. Route P2P nằm ở **bảng 97 (local_network)**, được consult ở rule priority 20000 cho socket **chưa bind tường minh** (trước implicit/default rules 23000/31000), và priority 16000 cho socket đã bind tường minh.
3. **[Fact]** `WifiP2pManager` docs: sau khi hình thành p2p connection, thiết bị "continues to maintain the uplink connection over mobile or any other available network" — P2P và uplink song song là bình thường.

**[Assumption]** Trên Android 11+ stock, UDP chưa bind tới subnet `192.168.49.0/24` *có thể* vẫn ra interface p2p nhờ rule 20000. Nhưng thực địa ghi nhận blackhole qua mobile data — cơ chế nghi vấn: OEM/Android ≤ 10 thiếu local-network handling, race route chưa kịp cài khi DHCP xong, group teardown giữa chừng, VPN app cài rule ưu tiên cao hơn.

**[Recommendation lịch sử, không phải triển khai hiện tại]** Bind tường minh từng được đề xuất để tăng tính xác định; P1 không xác nhận được cách này cho client. Hiện client auto-bind và dựa vào local-network routing; cần đo egress trên từng thiết bị mục tiêu, không coi kết quả là version-proof.

**STA + P2P concurrency [Fact + Assumption]:** concurrency là kỳ vọng chính thức, nhưng AOSP có đoạn "temporarily disconnect wifi" khi P2P operations — STA có thể rớt ngắn lúc tạo group. Không có API query STA+P2P concurrency (`isStaConcurrencyForLocalOnlyConnectionsSupported()` là STA+STA). PoC probe runtime.

---

## 6. Permissions & Lifecycle

### 6.1 Manifest — [Fact]

| Permission | Level | Lý do |
|---|---|---|
| `ACCESS_WIFI_STATE`, `CHANGE_WIFI_STATE` | normal | Bắt buộc cho mọi thao tác P2P |
| `INTERNET` | normal | Bắt buộc kể cả socket peer (docs của package p2p) |
| `ACCESS_NETWORK_STATE` | normal | ConnectivityManager/Network lookup |
| `NEARBY_WIFI_DEVICES` + `android:usesPermissionFlags="neverForLocation"` | dangerous | Khi target **API 33+** |
| `ACCESS_FINE_LOCATION` | dangerous | Khi target **< 33** (hoặc không khai `neverForLocation`) |
| `FOREGROUND_SERVICE` (28), `FOREGROUND_SERVICE_CONNECTED_DEVICE` (**34**) | normal | FGS (§6.2) |
| `WAKE_LOCK` | normal | Cho `WifiManager.WifiLock` |
| `<uses-feature android:name="android.hardware.wifi.direct" />` | — | Khuyến nghị chính thức |

**[Fact]** Quy tắc `discoverPeers` (nguyên văn docs): target TIRAMISU+ cần `NEARBY_WIFI_DEVICES` với `neverForLocation`; nếu không khai `neverForLocation` thì cần thêm `ACCESS_FINE_LOCATION`; target trước TIRAMISU cần `ACCESS_FINE_LOCATION`. Broadcast `WIFI_P2P_CONNECTION_CHANGED_ACTION` cần `ACCESS_WIFI_STATE` + (`ACCESS_FINE_LOCATION` hoặc `NEARBY_WIFI_DEVICES`).

### 6.2 Foreground Service — [Fact]

- **[Recommendation]** FGS type **`connectedDevice`**: cần `FOREGROUND_SERVICE_CONNECTED_DEVICE` + một trong `CHANGE_NETWORK_STATE`/`CHANGE_WIFI_STATE`/… — `CHANGE_WIFI_STATE` đã có. Mô tả type: "Interactions with external devices that require a … network connection" — đúng bản chất.
- **Không dùng `dataSync`**: Android 15 (target 35) giới hạn **6 giờ/24 giờ** cho tất cả service `dataSync`, có `onTimeout()`/ANR; cấm `dataSync` FGS từ `BOOT_COMPLETED`.
- Android 14 (target 34): bắt buộc khai `android:foregroundServiceType` + type permission.
- Broadcast receivers: `Context.RECEIVER_NOT_EXPORTED` (API 33) cho system P2P broadcasts. [Fact về level, Recommendation về lựa chọn]

### 6.3 Giữ kết nối sống — [Fact + Recommendation]

- `WifiManager.WifiLock` (`WIFI_MODE_FULL_HIGH_PERF`, cần `WAKE_LOCK`): giữ Wi-Fi radio tỉnh khi transfer dài. Không thắng được Wi-Fi toggle/Airplane mode của user.
- **[Fact — AOSP]** P2P interface có idle shutdown timeout **150 giây** (`P2P_INTERFACE_IDLE_SHUTDOWN_TIMEOUT_MS`) + group idle timers; framework toggle P2P power save quanh DHCP.
  → **[Recommendation]** FGS + WifiLock + QUIC `keep_alive_interval` ~10s khi transferring; kỳ vọng drop nếu group idle quá lâu.
- `MulticastLock`: không cần (QUIC unicast).
- Đã ghi nhận một lần truyền 200 MB khi màn hình A tắt từ 18:25:15 đến 18:26:10 (55 giây); chưa đạt yêu cầu ≥ 1 phút và chưa đo idle 150 giây hoặc lặp 3 lần (`todos/p4-survival.md`).

### 6.4 Tóm tắt hành vi theo phiên bản — [Fact]

| Phiên bản | Thay đổi liên quan |
|---|---|
| 13 (T) | `NEARBY_WIFI_DEVICES` + `neverForLocation`; receiver export flags |
| 14 (U) | FGS types bắt buộc (target 34); `GROUP_CLIENT_IP_PROVISIONING_MODE_*` (API 34) — IPv4-DHCP vs IPv6 link-local khi join |
| 15 (V) | FGS `dataSync` 6h/24h + BOOT_COMPLETED restriction (target 35) |
| Trước T | Bắt buộc `ACCESS_FINE_LOCATION` cho discovery |

---

## 7. Độ tin cậy — ghi nhận thực địa

| Vấn đề | Trạng thái | Xử lý |
|---|---|---|
| GO election không đoán trước khi dùng `connect()` | [Fact] phụ thuộc `groupOwnerIntent` | Dùng `createGroup()` trên A — GO xác định |
| `groupOwnerAddress` zeroes trên GO | [Fact] | §1.3 — đọc từ interface |
| Thời gian tạo group (scan + provisioning + DHCP) | [Assumption] vài giây | PoC đo; timeout pairing generous (QR 120s) |
| Discovery bị throttle/OEM quirk | [Assumption] | Join-by-credentials (API 29) là đường dự phòng bỏ discovery |
| Mất kết nối khi tắt màn hình | [Fact] power save + idle shutdown trong AOSP | FGS + WifiLock + keep-alive (§6.3) |
| **OEM chặn P2P**: Xiaomi V2217 (Android 12) `createGroup`/`discoverPeers` trả `failed=0` dù có quyền + location ON; OPPO PLD110 (Android 16) chạy bình thường | [Fact] 2026-11-28 | Fallback Wi-Fi LAN: host bind `wlan0` address, quảng bá qua QR (`LAN_HOST`/`LAN_CLIENT` trong `TransferRunner`) |
| P2P không hiện `Network` trong `getAllNetworks()` trên các máy P1 | [Fact] kết quả có điều kiện | Không gọi `bindSocket` khi không tìm thấy Network; host bind IP P2P, client auto-bind (§4) |
| Máy 32-bit (armeabi-v7a) không load được `.so` nếu APK chỉ có arm64 | [Fact] | Build cả 2 ABI (`build.gradle.kts`) |

---

## 8. Phương án tích hợp tối thiểu (khớp PoC)

1. **Manifest** đúng §6.1.
2. **Kết nối:** A `createGroup()`; B `discoverPeers` → `connect(...)`, hoặc join-by-credentials (`WifiP2pConfig.Builder`, API 29+). Nghe `WIFI_P2P_CONNECTION_CHANGED_ACTION` (`RECEIVER_NOT_EXPORTED`) → `requestConnectionInfo` + `requestGroupInfo`.
3. **Địa chỉ:** B → `groupOwnerAddress`; A → địa chỉ từ interface `WifiP2pGroup.getInterface()` (né anonymize). QR chứa địa chỉ A.
4. **Socket:** host Kotlin bind `(p2pLocalAddr, port)` → probe `allNetworks` khớp interface → nếu có thì thử `network.bindSocket(fd)` → `detachFd()` dup, đóng socket Java gốc → `Int` qua UniFFI. Client `Session` tạo endpoint auto-bind trong Rust.
5. **Rust/Quinn:** `UdpSocket::from_raw_fd(fd)` → `Endpoint::new(..., quinn::default_runtime().unwrap())` — không custom socket abstraction.
6. **Lifecycle:** FGS `connectedDevice` từ user action; `WifiLock` trong lúc transfer.

**Acceptance tests của PoC (bắt buộc trước khi lock thiết kế socket):**

- (a) Transfer thành công khi **mobile data BẬT + STA Wi-Fi BẬT** (rủi ro cốt lõi);
- (b) Ghi nhận interface nào egress thực sự (chứng minh binding trên từng thiết bị);
- (c) Transfer ≥ 1 phút với màn hình tắt;
- (d) Xử lý group teardown / reconnect giữa chừng.

---

## 9. Open items (chưa kết luận — phải PoC)

1. **P1 trên thiết bị đã đo:** không thấy P2P `Network`; client auto-bind echo có điều kiện, bind IP P2P cho egress không hoạt động. Chưa thể suy rộng cho mọi OEM (§2.2, §7).
2. SELinux với `SO_BINDTODEVICE` trên từng OEM (chỉ liên quan fallback).
3. Hành vi trên Android ≤ 10 (chưa kiểm local-network routing) — **[Recommendation]** đặt minSdk = 26+ và chỉ cam kết test từ Android 11.
4. Bất kỳ thiết kế nào nhắc `WifiP2pNetworkSpecifier` → coi là bug (§2.1).

---

## Nguồn tham khảo

- [WifiP2pManager](https://developer.android.com/reference/android/net/wifi/p2p/WifiP2pManager) · [WifiP2pInfo](https://developer.android.com/reference/android/net/wifi/p2p/WifiP2pInfo) · [WifiP2pGroup](https://developer.android.com/reference/android/net/wifi/p2p/WifiP2pGroup) · [WifiP2pConfig](https://developer.android.com/reference/android/net/wifi/p2p/WifiP2pConfig) · [WifiP2pConfig.Builder](https://developer.android.com/reference/android/net/wifi/p2p/WifiP2pConfig.Builder)
- [Network](https://developer.android.com/reference/android/net/Network) (`bindSocket` overload + mức API) · [NetworkSpecifier](https://developer.android.com/reference/android/net/NetworkSpecifier)
- [Foreground service types](https://developer.android.com/develop/background-work/services/fgs/service-types) · [Android 15 behavior changes](https://developer.android.com/about/versions/15/behavior-changes-15)
- AOSP: `WifiP2pServiceImpl` (GO IP 192.168.49.1, `addInterfaceToLocalNetwork`, idle shutdown), `NetdWrapper`, `RouteController.h` (bảng 97, priority rules), `Network.java` (`bindSocketToNetwork` fwmark), `NetdClient.cpp` (ON_CONNECT fwmark)
- Linux kernel `net/core/sock.c` (SO_BINDTODEVICE capability, v5.4 vs ≥5.7)
- [docs.rs/quinn 0.11.12 — Endpoint](https://docs.rs/quinn/0.11.12/quinn/struct.Endpoint.html) (`Endpoint::new` BYO socket)
