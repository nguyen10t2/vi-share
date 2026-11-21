# PoC P1 — P2P Network visibility & Egress path

> **PoC blocker #1** — kết quả quyết định cơ chế bind socket trong [`../android-networking.md`](../android-networking.md) §4.
> Rủi ro nếu bỏ qua: thiết kế socket binding sai → blackhole qua mobile data → thiết kế lại ở Phase 4.
> Thiết bị: ≥ 2 máy Android thật, **khác phiên bản OS** (1 máy ≤ Android 12, 1 máy ≥ Android 13). Lý tưởng: khác hãng.

## 1. Chuẩn bị

- [ ] App test tối giản (kotlin-android thuần, không Compose): 2 nút (A: tạo nhóm / B: quét+kết nối) + màn hình log
- [ ] Manifest: `ACCESS_WIFI_STATE`, `CHANGE_WIFI_STATE`, `INTERNET`, `ACCESS_NETWORK_STATE`, `NEARBY_WIFI_DEVICES` (`neverForLocation`) + `ACCESS_FINE_LOCATION`, `WAKE_LOCK` — theo [`../android-networking.md`](../android-networking.md) §6.1
- [ ] Bật `uses-feature android.hardware.wifi.direct`
- [ ] Chuẩn bị `adb shell` access để đo routing (`ip rule`, `ip route`, `/sys/class/net/*/statistics`)

## 2. Thiết lập Wi-Fi Direct

- [ ] A: `WifiP2pManager.initialize` → `createGroup()` (autonomous — A là GO)
- [ ] A: lấy interface `WifiP2pGroup.getInterface()` (vd `p2p-p2p0-0`), đọc IP của A qua `NetworkInterface.getByName(iface)` — **không** dùng `groupOwnerAddress` trên A (bị anonymize, [`../android-networking.md`](../android-networking.md) §1.3)
- [ ] A: **kiểm tra** `groupOwnerAddress` trên A có phải địa chỉ toàn số 0 không (xác nhận hành vi anonymize trên thiết bị thật)
- [ ] B: `discoverPeers` → `connect(WifiP2pConfig(deviceAddress)`
- [ ] B: `requestConnectionInfo` → ghi `groupOwnerAddress` (đây là địa chỉ đích)
- [ ] Ghi log SSID/passphrase nhóm (từ `WifiP2pGroup`) — cần cho bước UDP

## 3. Inventory Network objects (câu hỏi trọng tâm)

- [ ] Trên **cả 2 máy**, in: `ConnectivityManager.getAllNetworks()` → với mỗi network: `getLinkProperties(n).interfaceName`, `getNetworkCapabilities(n)` (transport types)
- [ ] Đối chiếu: có network nào có `interfaceName == WifiP2pGroup.getInterface()` không?
- [ ] Ghi nhận `WifiNetworkSpecifier`/`WifiP2pNetworkSpecifier` — xác nhận không dùng được (giả định đã kiểm docs, [`../android-networking.md`](../android-networking.md) §2.1)

## 4. UDP egress tests (3 kịch bản — với mobile data + STA Wi-Fi BẬT)

Mỗi kịch bản: B gửi 100 datagram/giây trong 10 giây tới `groupOwnerAddress:port`; A đếm nhận được bao nhiêu.

- [ ] **Test 1 — socket chưa bind:** `DatagramSocket()` không bind, gửi đi. Nhận được mấy gói?
- [ ] **Test 2 — bind địa chỉ p2p:** socket bind `(ip_p2p_của_B, 0)` rồi gửi. Nhận được mấy gói?
- [ ] **Test 3 — `network.bindSocket`:** nếu §3 tìm thấy Network → `bindSocket(ParcelFileDescriptor.fromDatagramSocket(s).getFd())` trước khi gửi. Nhận được mấy gói?
- [ ] Với mỗi test, ghi **bằng chứng egress** phía B: `adb shell ip rule`, `ip route get <GO_IP>`, counter `/sys/class/net/p2p-*/statistics/tx_packets` vs `rmnet*/wlan*`
- [ ] Lặp Test 1 với **mobile data TẮT** (baseline — phải hoạt động)

## 5. Ma trận thiết bị

- [ ] Máy 1 (Android 13): Xiaomi 2201117SG (API 33) — kết quả Test 1/2/3 + egress evidence
- [ ] Máy 2 (Android 16): OPPO PLD110 (API 36) — kết quả Test 1/2/3 + egress evidence
- [ ] (Nếu có) máy thứ 3 khác hãng: như trên

## Done when

- [x] Trả lời được: **P2P có hiện thành `Network` trong `getAllNetworks()` trên thiết bị mục tiêu không?** Không
- [x] Chốt được cơ chế bind cho thiết kế: không có P2P `Network`; unbound socket đi qua route table97, bind địa chỉ P2P không hoạt động
- [x] Xác nhận traffic đi đúng interface p2p khi mobile data + STA Wi-Fi bật (có echo có điều kiện)
- [x] Ghi kết luận vào [`../android-networking.md`](../android-networking.md) §2.2/§5

## Kết luận PoC (điền sau khi chạy)

```text
P2P Network object:        không (OPPO Android 16/API36; Xiaomi Android 13/API33)
Cơ chế bind chốt:          unbound socket + route P2P table97; bind địa chỉ P2P không hoạt động; không có P2P Network để bindSocket
Egress với data+STA bật:   đạt có điều kiện — Test1 12/20 echo; Test2 0/20; Test3 không có matching P2P Network
Ghi chú OEM:
  OPPO là GO 192.168.49.1/p2p0 UP
  Xiaomi là client 192.168.49.185/p2p0 UP
  Hai máy kết nối P2P thành công và route 192.168.49.1 đi qua p2p0/table97
  `getAllNetworks()` chỉ thấy wlan0/cellular trên app test; không thấy P2P Network
  Baseline mobile data tắt: Test1 17/20 echo; Test2 0/20
Trạng thái thực thi:        ĐẠT CÓ ĐIỀU KIỆN — unbound UDP đi qua P2P; bind-address không dùng được
```
