# PoC P4 — Screen-off / Idle survival

> Xác nhận [`../android-networking.md`](../android-networking.md) §6.3: FGS `connectedDevice` + `WifiLock` + QUIC keep-alive đủ giữ transfer sống; đo phản ứng của P2P idle shutdown (AOSP: 150 giây).
> Rủi ro nếu bỏ qua: transfer file lớn bị cắt khi tắt màn hình / group idle — lỗi thực địa khó debug.

## 1. Nền tảng giữ kết nối

- [ ] Foreground Service `foregroundServiceType="connectedDevice"` + permission `FOREGROUND_SERVICE_CONNECTED_DEVICE` (Android 14+)
- [ ] `WifiManager.WifiLock(WIFI_MODE_FULL_HIGH_PERF)` acquire từ lúc bắt đầu transfer, release khi xong (cần `WAKE_LOCK`)
- [ ] QUIC `TransportConfig::keep_alive_interval(Some(Duration::from_secs(10)))` khi transferring
- [ ] Log: thời điểm acquire/release WifiLock, trạng thái FGS

## 2. Test tắt màn hình

- [ ] Transfer file lớn (≥ 500 MB) giữa 2 máy qua Wi-Fi Direct
- [ ] **Giữa chừng** (sau ~20% dung lượng): tắt màn hình ≥ 1 phút
- [ ] Theo dõi byte counter phía nhận (log mỗi 5 giây) — transfer có tiếp tục không, có stall không?
- [ ] Lặp 3 lần; ghi lần nào fail ở %

## 3. Test idle (P2P shutdown)

- [ ] Ghim cặp thiết bị, để session **không có traffic > 150 giây** (mốc `P2P_INTERFACE_IDLE_SHUTDOWN_TIMEOUT_MS` trong AOSP — [`../android-networking.md`](../android-networking.md) §6.3)
- [ ] Keep-alive QUIC bật — group có bị shutdown không? (`WifiP2pGroup` còn không, interface còn không)
- [ ] Lặp lại với keep-alive **tắt** để so sánh
- [ ] Nếu group chết: đo thời gian từ idle tới shutdown; xác nhận cơ chế reconnect cần thiết (hay không) cho Phase 4

## 4. Khác biệt thiết bị

- [ ] Máy 1 (hãng A) vs Máy 2 (hãng B): kết quả có lệch nhau không?
- [ ] Ghi mọi khác biệt (OEM power save, "Wi-Fi optimization" trong cài đặt — ghi lại tên cài đặt ảnh hưởng)

## Done when

- [ ] Transfer ≥ 500 MB hoàn tất qua màn hình tắt ≥ 1 phút (3/3 lần) — **hoặc** phát hiện bước bổ sung cần thiết (vd: partial wakelock, yêu cầu người dùng tắt "Wi-Fi optimization")
- [ ] Kết luận idle: keep-alive có đủ giữ group qua mốc 150 giây không
- [ ] Ghi kết luận vào [`../android-networking.md`](../android-networking.md) §6.3

## Kết luận PoC (cập nhật một phần)

Kết quả 200 MB được ghi tại [`phase-4-android-integration.md`](phase-4-android-integration.md); các dòng chưa đo bên dưới vẫn là mẫu, không phải kết quả.

```text
Screen-off transfer:       3/3 / x/y (ghi % fail)
Idle 150s + keep-alive:    group sống / chết
Idle 150s không keep-alive: group sống / chết
Cài đặt OEM ảnh hưởng:     (ghi)
Bước bổ sung cần thiết:    (ghi / không)
Trạng thái thực thi:        MỘT PHẦN — 200 MB, màn hình A tắt 18:25:15–18:26:10 (55 giây), MD5 khớp; chưa đạt tiêu chí ≥1 phút/500 MB/3 lần; idle chưa đo
Thiết bị thực địa:          Xiaomi 2201117SG / Android 13 + OPPO PLD110 / Android 16
```
