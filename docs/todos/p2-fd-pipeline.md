# PoC P2 — FD handover + Build pipeline (Kotlin → Quinn)

> Xác nhận data-plane design ([`../dependencies.md`](../dependencies.md) §5): Kotlin mở socket, bàn giao FD `i32` qua UniFFI, Rust dựng `quinn::Endpoint` từ fd.
> Rủi ro nếu bỏ qua: toàn bộ luồng file qua FD phụ thuộc bước này; sai ownership → crash/double-close.

## 1. Toolchain & build

- [x] `rustup target add aarch64-linux-android`
- [x] Cài `cargo-ndk` 4.1.2; NDK r29 đã trỏ qua `ANDROID_NDK_HOME`
- [x] `cargo ndk -t arm64-v8a build` trong workspace → ra `libvishare_ffi.so`
- [ ] Kotlin binding: `cargo run --features=uniffi/cli --bin uniffi-bindgen -- generate --library target/.../libvishare_ffi.so --language kotlin --out-dir <gen>` (proc-macro mode — bắt buộc library mode)
- [ ] Gradle: thêm `net.java.dev.jna:jna:5.12.0@aar`, `kotlinx-coroutines-core ≥ 1.6`, task `Exec` gọi uniffi-bindgen, copy `.so` vào `src/main/jniLibs/arm64-v8a/`
- [ ] `System.loadLibrary(...)` lúc app init

## 2. FFI tối thiểu trong `vishare-ffi`

- [ ] `#[uniffi::export] fn start_endpoint(fd: i32, local_addr: String, server_mode: bool) -> Result<(), FfiError>`
- [ ] Rust: `unsafe { std::net::UdpSocket::from_raw_fd(fd) }` (`std::os::fd::FromRawFd`) → `quinn::Endpoint::new(EndpointConfig::default(), server_config_opt, socket, quinn::default_runtime().unwrap())`
- [ ] Log rõ: fd nhận được, socket local addr sau khi dựng, Endpoint bind thành công
- [ ] `stop_endpoint()`: drop Endpoint → socket đóng trong Rust (log)

## 3. Kotlin side

- [ ] `DatagramSocket().apply { bind(InetSocketAddress(ipP2p, port)) }` — **không** `connect()`
- [ ] (Thử, theo kết luận P1) `network.bindSocket(ParcelFileDescriptor.fromDatagramSocket(s).getFd())`
- [ ] `val fd = ParcelFileDescriptor.fromDatagramSocket(s).detachFd()` → truyền `Int` qua UniFFI
- [ ] **Quy tắc ownership:** sau `detachFd()` Kotlin không được close socket — log phía Kotlin khi socket object bị GC để xác nhận không có close nào xảy ra

## 4. Smoke test

- [ ] Server test QUIC trên desktop (quinn example tối thiểu, cert tự sinh) nghe trên LAN
- [ ] Android (client) connect tới desktop qua Wi-Fi Direct/LAN → **QUIC handshake thành công**
- [ ] Đảo chiều: Android server, desktop client → accept hoạt động
- [ ] Kiểm tra fd lifecycle: `lsof`/`/proc/self/fd` trước/sau `stop_endpoint()` — fd được đóng đúng 1 lần

## Done when

- [ ] QUIC handshake chạy được **trên máy Android thật** với socket đến từ Kotlin qua fd
- [ ] Không crash, không fd leak, không double-close
- [ ] Pipeline build `.so` + sinh Kotlin binding chạy lại được bằng 1 lệnh (ghi lệnh vào đây): `________________`

## Kết luận PoC (điền sau khi chạy)

```text
Build pipeline:            OK — OPPO PLD110, Android 16, arm64-v8a; NDK r29
FD handover:               CHƯA CHẠY — P1 fail; cần sửa data-plane egress trước
Ownership/double-close:    sạch / có vấn đề (ghi)
Handshake Android↔Desktop: đạt / fail
Trạng thái thực thi:        BUILD PASS; FD lifecycle và handshake chưa chạy
Thiết bị xác nhận build:   Xiaomi 2201117SG / Android 13 + OPPO PLD110 / Android 16 (adb arm64)
```
