# ViShare

ViShare là ứng dụng Android thử nghiệm chia sẻ file trực tiếp giữa hai thiết bị qua Wi-Fi Direct. Giao diện Kotlin/Jetpack Compose quản lý kết nối và file; lõi Rust xử lý ghép nối, QUIC/TLS và truyền dữ liệu. Dự án không cần tài khoản hay máy chủ trung gian cho luồng Wi-Fi Direct.

## Chức năng và giới hạn hiện tại

- Một máy tạo mã QR, máy còn lại quét để tham gia nhóm Wi-Fi Direct và kết nối. Mã mời có thời hạn; có thể tạo lại khi hết hạn.
- Sau khi ghép nối, cả hai máy đều có thể chọn file để gửi; file gửi được xếp hàng tuần tự. Giao diện hiển thị trạng thái, tiến độ, tốc độ và nhật ký; hỗ trợ tiếng Việt/Anh và giao diện sáng/tối.
- File nhận được lưu vào `Download/ViShare`: Android 10 trở lên dùng MediaStore, Android 8–9 dùng file API. Ứng dụng dùng foreground service và khóa Wi-Fi/CPU để hỗ trợ truyền khi màn hình tắt.
- Rust dùng Quinn/QUIC, TLS, mã kiểm tra SAS và BLAKE3 để kiểm tra dữ liệu. **Luồng ứng dụng hiện tự xác nhận SAS và tự chấp nhận file đến**, không yêu cầu người dùng xác nhận từng lần. Không coi việc hiển thị SAS là xác minh thủ công bắt buộc; chỉ kết nối với thiết bị đáng tin cậy.
- Đây là bản thử nghiệm, không nên coi là bản phát hành bảo mật: manifest vẫn export các broadcast receiver dành cho smoke test và điều khiển truyền file qua adb. Màn hình PoC và các đường thử nghiệm vẫn có trong app.
- Android 8.0 trở lên (API 26), thiết bị cần hỗ trợ Wi-Fi Direct; bản build hiện chỉ đóng gói thư viện native cho `arm64-v8a` và `armeabi-v7a`, không phải x86/x86_64.

## Cấu trúc

| Đường dẫn | Nội dung |
| --- | --- |
| `app/` | Ứng dụng Android, Gradle Wrapper và cấu hình tích hợp Rust. |
| `crates/vishare-core/` | Logic identity, pairing, protocol, transport và transfer. |
| `crates/vishare-ffi/` | API UniFFI, session và công cụ sinh Kotlin bindings. |
| `docs/` | Tài liệu thiết kế, nghiên cứu và kế hoạch; một số tài liệu mô tả giai đoạn hoặc đề xuất cũ, không nhất thiết phản ánh trạng thái hiện tại. |

## Chuẩn bị môi trường

- Rust và Cargo: workspace khai báo Rust tối thiểu **1.88**, edition 2024; cần cả toolchain host để build công cụ sinh binding.
- Cài hai target Android và `cargo-ndk`:

  ```sh
  rustup target add aarch64-linux-android armv7-linux-androideabi
  cargo install cargo-ndk
  ```

- Android SDK Platform **37**, Android NDK và Android SDK Build Tools. Cấu hình đường dẫn SDK bằng Android Studio, `ANDROID_HOME` hoặc `app/local.properties` (`sdk.dir=...`). `cargo-ndk` cần tìm được NDK đã cài trong SDK.
- JDK cho Gradle: dự án dùng Gradle Wrapper **9.6.0**, Android Gradle Plugin **9.5.2** và cấu hình biên dịch Java 11. Nếu có `app/gradle/gradle-daemon-jvm.properties` trong môi trường cục bộ thì Gradle còn áp dụng tiêu chí JVM trong file đó; file này được gitignore. Lần xác minh dưới đây dùng JDK 25.
- Cần kết nối mạng khi tải toolchain, Gradle hoặc dependency lần đầu. Có thể dùng Android Studio mở thư mục `app/`.

## Build

Từ thư mục gốc, build và kiểm thử Rust trên máy host:

```sh
cargo build --workspace --locked
cargo test --workspace --locked
```

Build APK debug:

```sh
cd app
./gradlew :app:assembleDebug
```

Trên Windows dùng `gradlew.bat` thay `./gradlew`. APK debug nằm tại `app/app/build/outputs/apk/debug/app-debug.apk` tính từ gốc dự án.

### APK release trên GitHub Actions

Workflow `.github/workflows/android-release.yml` chạy khi push lên nhánh `main` hoặc chạy thủ công qua **Actions**. Sau khi build, ký và kiểm tra chữ ký, workflow tải APK lên artifact `ViShare-release-apk` trong lần chạy đó; workflow không tạo GitHub Release.

Trong repository **Settings → Secrets and variables → Actions**, cấu hình các repository secret:

- `ANDROID_KEYSTORE_BASE64`: nội dung file keystore release đã mã hóa Base64 một dòng (Linux: `base64 -w 0 release.jks`).
- `ANDROID_KEYSTORE_PASSWORD`: mật khẩu keystore.
- `ANDROID_KEY_ALIAS`: alias của khóa ký.
- `ANDROID_KEY_PASSWORD`: mật khẩu khóa ký.

Giữ keystore và mật khẩu ở nơi an toàn, không commit vào repository. Dùng cùng khóa cho các phiên bản tiếp theo để Android cho phép cập nhật ứng dụng; APK ký bằng khóa release khác khóa debug hiện cài có thể yêu cầu gỡ bản cũ, làm mất dữ liệu ứng dụng. Nếu thiếu secret, bước ký sẽ thất bại và không xuất artifact.

Gradle tự chạy `cargo ndk` build `vishare-ffi` ở chế độ release cho cả hai ABI, sau đó chạy `uniffi-bindgen` từ thư viện arm64 để sinh Kotlin bindings trước `preBuild`. Thư viện `.so` được đưa vào `app/app/src/main/jniLibs/`, bindings vào `app/app/src/main/java/uniffi/`; cả hai là đầu ra sinh tự động và được gitignore. Do đó ngay cả build debug Android cũng cần Rust, cả hai target và NDK. Thiếu `ktlint` có thể tạo cảnh báo định dạng binding mà không làm build thất bại.

## Kiểm thử

```sh
# Từ thư mục gốc: test cả hai crate
cargo test --workspace --locked

# Từ thư mục app/: unit test JVM và lint Android
./gradlew :app:testDebugUnitTest
./gradlew :app:lintDebug

# Instrumented test: cần thiết bị/emulator Android tương thích đã kết nối
./gradlew :app:connectedDebugAndroidTest
```

Hai test Rust được đánh dấu `ignored` mặc định: truyền file 1 GiB và test chờ timeout 30 giây. Chỉ chạy thêm khi chủ động chấp nhận thời gian và dung lượng:

```sh
cargo test -p vishare-core -- --ignored
```

Để thử luồng thực tế, cài APK debug lên **hai thiết bị Android ARM hỗ trợ Wi-Fi Direct**, bật Wi-Fi và mở app trên cả hai. Cấp quyền Wi-Fi lân cận hoặc vị trí theo phiên bản Android và quyền camera cho máy quét; trên Android 8–9 việc ghi file cần quyền lưu trữ. Trên một máy chọn **Mã QR của tôi**, trên máy kia chọn **Quét QR**; sau khi kết nối, chọn file để gửi và kiểm tra file trong `Download/ViShare` trên máy nhận. Kết quả phụ thuộc thiết bị và phiên bản Android; unit test không thay thế kiểm thử trên máy thật.

Ví dụ QUIC desktop trong `crates/vishare-core/examples/quic_smoke.rs` chỉ là smoke test dùng verifier không an toàn, không phải luồng pairing của ứng dụng.

## Tài liệu tham khảo

- `docs/architecture.md` — kiến trúc và các quyết định thiết kế.
- `docs/pairing-protocol.md`, `docs/security.md` — thiết kế ghép nối và mô hình bảo mật.
- `docs/android-networking.md` và `docs/todos/` — nghiên cứu Android và các bước thử nghiệm.
- `docs/research/p2p-private-lan.md` — nghiên cứu mạng LAN riêng, băng tần và cách xác định địa chỉ host.
