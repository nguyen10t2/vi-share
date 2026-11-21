# PoC P2 — FD handover + Build pipeline (Kotlin → Quinn)

> Xác nhận data-plane design ([`../dependencies.md`](../dependencies.md) §5): Kotlin mở socket, bàn giao FD `i32` qua UniFFI, Rust dựng `quinn::Endpoint` từ fd.
> Rủi ro nếu bỏ qua: toàn bộ luồng file qua FD phụ thuộc bước này; sai ownership → crash/double-close.

## 1. Toolchain & build

- [x] `rustup target add aarch64-linux-android`
- [x] Cài `cargo-ndk` 4.1.2; NDK r29 đã trỏ qua `ANDROID_NDK_HOME`
- [x] `cargo ndk -t arm64-v8a build` trong workspace → ra `libvishare_ffi.so`
- [x] Kotlin binding: `cargo run -p vishare-ffi --features uniffi/cli --bin uniffi-bindgen -- generate --library target/aarch64-linux-android/debug/libvishare_ffi.so --language kotlin --out-dir app/app/src/main/java` (proc-macro mode — bắt buộc library mode; bin `uniffi-bindgen` nằm trong `vishare-ffi` vì workspace Cargo là manifest ảo — lệnh `cargo run --bin uniffi-bindgen` gốc của docs không chạy được từ root)
- [x] Gradle: thêm `net.java.dev.jna:jna:5.12.0@aar`, `kotlinx-coroutines-core ≥ 1.6`, task `Exec` gọi uniffi-bindgen, copy `.so` vào `src/main/jniLibs/arm64-v8a/` (cargo-ndk `-o` tự đặt đúng ABI dir)
- [x] `System.loadLibrary(...)` lúc app init (`smoke/QuicSmoke.kt`)

## 2. FFI tối thiểu trong `vishare-ffi`

- [x] `#[uniffi::export] fn start_endpoint(fd: i32, local_addr: String, server_mode: bool) -> Result<String, FfiError>` (trả chuỗi trạng thái để Kotlin log)
- [x] Rust: `unsafe { std::net::UdpSocket::from_raw_fd(fd) }` (`std::os::fd::FromRawFd`) → `quinn::Endpoint::new(EndpointConfig::default(), server_config_opt, socket, TokioRuntime)`
- [x] Log rõ: fd nhận được, socket local addr sau khi dựng, Endpoint bind thành công (trong chuỗi trạng thái trả về)
- [x] `stop_endpoint()`: drop Endpoint → socket đóng trong Rust (log `socket_fd=released`)

## 3. Kotlin side

- [x] Server: `DatagramSocket().apply { bind(InetSocketAddress(ipP2p, port)) }` — **không** `connect()`; client: auto-bind theo kết luận P1 (Test1 unbound)
- [x] (Thử, theo kết luận P1) `network.bindSocket(...)` — log kết quả: "no matching P2P Network" trên cả 2 máy (đúng kỳ vọng)
- [x] `val fd = ParcelFileDescriptor.fromDatagramSocket(s).detachFd()` → truyền `Int` qua UniFFI
- [x] **Quy tắc ownership (ĐÃ SỬA — kết luận đo trên thiết bị + source AOSP):** `fromDatagramSocket()` giữ **một dup** của fd ("holds a dup of the original FileDescriptor... you must still close the DatagramSocket") — nên sau `detachFd()` Kotlin **PHẢI close socket** (fd gốc phía Java); fd Rust nhận là dup riêng, close socket không ảnh hưởng. Quy tắc cũ "không được close" gây giữ port tới khi GC (đã quan sát: port 45678 bị giữ nhiều phút sau `stop`, biến mất khi process chết). Log bằng chứng: `FdHandover: detached fd=.. — Java socket closed, Rust owns the dup`

## 4. Smoke test

- [x] Server test QUIC trên desktop (quinn example tối thiểu, cert tự sinh) nghe trên LAN — `cargo run --example quic_smoke -- server 0.0.0.0:45678`; loopback server↔client chạy 2 lần liên tiếp, tái bind ngay sau stop OK
- [x] **QUIC handshake trên máy Android thật với socket từ Kotlin qua fd** — Android↔Android qua Wi-Fi Direct (Xiaomi 192.168.49.185 → OPPO GO 192.168.49.1), handshake ~60ms, 5/5 session
- [ ] Android (client) connect tới desktop qua Wi-Fi Direct/LAN — **không chạy được trong môi trường hiện tại**: MIUI policy routing đẩy traffic sang `rmnet_data3 table 1030` thay vì STA wlan0 (`ip route get 192.168.100.44` → via mobile data); tắt data thì "Network is unreachable". Giới hạn môi trường, không phải code — phone↔phone đã chứng minh handshake
- [x] Kiểm tra fd lifecycle: đếm `/proc/self/fd` trước/sau `stop_endpoint()` — fd giảm đúng sau stop (OPPO 129→128, Xiaomi 131→130 mỗi vòng); `/proc/net/udp6` xác nhận port giải phóng khi `drained=true`; không double-close, không crash

## Done when

- [x] QUIC handshake chạy được **trên máy Android thật** với socket đến từ Kotlin qua fd
- [x] Không crash, không fd leak, không double-close (đo fd count + `/proc/net/udp6` qua `adb shell`)
- [x] Pipeline build `.so` + sinh Kotlin binding chạy lại được bằng 1 lệnh (ghi lệnh vào đây): `cd app && ./gradlew :app:assembleDebug`

## Kết luận PoC (điền sau khi chạy)

```text
Build pipeline:            OK — 1 lệnh gradlew; NDK r29; uniffi-bindgen library mode (bin trong vishare-ffi)
FD handover:               OK — detachFd → Rust UdpSocket::from_raw_fd → quinn Endpoint; 5/5 session
Ownership/double-close:    SẠCH — nhưng quy tắc phải ĐẢO NGƯỢC tài liệu: fromDatagramSocket tạo DUP,
                           Kotlin PHẢI close socket sau detach (AOSP javadoc + đo fd thiết bị)
Handshake Android↔Android: OK — qua Wi-Fi Direct P2P, ~60ms, 5/5 (OPPO GO ↔ Xiaomi client)
Handshake Android↔Desktop: KHÔNG CHẠY ĐƯỢC (môi trường) — MIUI route traffic sang mobile data;
                           desktop→phone ping OK, phone→desktop không route được qua STA
Handshake desktop loopback: OK — quic_smoke server/client, tái bind ngay sau stop (drained=true)
Ghi chú kỹ thuật:
  - stop_endpoint phải chờ quinn driver drain (wait_idle bounded 5s) nếu không bind lại sẽ
    EADDRINUSE (socket đóng bất đồng bộ sau close)
  - Test harness dùng cached pool: accept block tới 120s không được chặn stop/SAS
  - MIUI: cần bật stayon (svc power stayon true) — màn hình tắt (dozing) thì broadcast bị drop
Trạng thái thực thi:        PASS — phần thiết bị hoàn tất, trừ smoke Android↔Desktop do môi trường mạng
Thiết bị xác nhận build:   Xiaomi 2201117SG / Android 13 + OPPO PLD110 / Android 16 (adb arm64)
```
