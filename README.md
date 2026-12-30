# ViShare

**Chia sẻ file trực tiếp giữa hai thiết bị Android với lõi Rust và QUIC.** ViShare sử dụng Wi-Fi Direct để tạo kết nối cục bộ, không cần tài khoản, Internet hay máy chủ trung gian trong luồng này. Một máy tạo mã QR, máy còn lại quét để ghép nối; sau đó cả hai đều có thể gửi file.

**Trạng thái:** MVP thử nghiệm, đã truyền file giữa các thiết bị thật. [Tải APK mới nhất](https://github.com/nguyen10t2/vi-share/releases/latest) · [Các bản phát hành](https://github.com/nguyen10t2/vi-share/releases)

## Desktop — yêu cầu dự thảo

[ViShare Desktop](docs-desktop/README.md) có ứng dụng thử nghiệm, **chưa hoàn thành MVP hoặc cam kết phát hành**. Yêu cầu giai đoạn sau hướng tới một admin quản lý một nhóm, thêm thành viên có danh tính lâu dài; peer thường chỉ chat và gửi/nhận file, không quản trị, xem hay điều khiển máy khác. Danh sách thành viên và danh tính tin cậy dự kiến lưu bền; chat và phiên là tạm thời. MAC không dùng làm xác thực; không bảo đảm một admin duy nhất tuyệt đối khi LAN phân mảnh.

Desktop hướng tới Linux và Windows, chỉ liên lạc trong LAN; admin do người triển khai cấu hình thủ công. Hiện chỉ có một máy Linux để kiểm thử; Windows và kiểm thử nhiều máy chưa được xác minh.

**MVP 1 desktop:** hai peer tìm thấy nhau qua discovery, chọn kết nối, chat realtime và gửi/nhận nhiều file, kể cả đồng thời hai chiều, với thanh tiến độ. Admin, quản lý thành viên và xem màn hình thuộc MVP sau, không chặn MVP 1.

Desktop hiện có kết nối bằng mã mời, xác nhận SAS, truyền file và chat tạm trong phiên; đã kiểm thử loopback trên Linux. Discovery và kiểm thử trên hai máy thật, Windows vẫn chưa hoàn tất.

Mỗi cặp xác thực ID-pass và hai bên chấp thuận; mỗi phiên xem cần hai bên đồng ý và quyền OS. Desktop chỉ xem màn hình; điều khiển chuột/bàn phím từ xa nằm ngoài phạm vi hiện tại. Cần quyết định với bên quản lý liệu có chế độ consent hợp lệ cho máy không người ngồi hay không; hiện không mặc định tự chấp thuận hoặc giám sát ngầm.

## Tốc độ thực nghiệm

Một lượt đo nội bộ ghi nhận thông lượng payload khoảng **205 Mbps** khi truyền tệp 209,7 MB trong 8,2 giây giữa OPPO PLD110 (group owner) và vivo V2361A qua nhóm Wi-Fi Direct ở 5765 MHz. Hash BLAKE3 của tệp nhận khớp. Tốc độ được tính theo byte tệp và thời gian ghi nhận: `209,7 × 8 / 8,2 ≈ 204,6 Mbps`; 1 MB/s = 8 Mbps.

Đây là **một kết quả thực nghiệm, không phải tốc độ bảo đảm hay benchmark đối chứng**. Số lượt lặp và điều kiện đo chưa đầy đủ; kết quả thực tế phụ thuộc thiết bị, mạng, khoảng cách, lưu trữ và cách tính thời gian. Chưa có đủ dữ liệu để kết luận QUIC nhanh hơn các ứng dụng hoặc giao thức khác. Chi tiết: [tài liệu nghiên cứu](docs/research/p2p-private-lan.md) và [báo cáo](docs/report.tex).

## Công nghệ

| Thành phần | Vai trò |
| --- | --- |
| **Rust** | Lõi ghép nối, giao thức và truyền file; chia sẻ API với Android qua UniFFI. |
| **Tokio** | Điều phối các tác vụ bất đồng bộ trong lõi. |
| **QUIC / Quinn** | Truyền dữ liệu tin cậy qua UDP, dùng stream điều khiển và stream dữ liệu. ViShare dùng giao thức riêng trên QUIC, không phải HTTP/3. |
| **TLS 1.3 / Rustls** | Bảo vệ kết nối; máy quét kiểm tra vân tay chứng chỉ từ mã QR. |
| **BLAKE3** | Kiểm tra tính toàn vẹn nội dung file sau khi truyền. |
| **Kotlin / Jetpack Compose** | Giao diện Android, quản lý quyền, file và tích hợp Wi-Fi Direct. |

## Tính năng MVP

- Ghép nối bằng QR có thời hạn; không cần nhập địa chỉ hoặc tạo tài khoản.
- Gửi file từ cả hai phía sau khi ghép nối; mỗi máy chỉ gửi một file tại một thời điểm, lượt gửi mới bị chặn khi đang gửi. Hiển thị trạng thái, tiến độ và tốc độ.
- Core giới hạn tối đa 5 lượt nhận đang chạy và 5 yêu cầu nhận đang chờ trên mỗi phiên; cấu hình tại `TRANSFER_LIMIT`. Hai chiều có thể hoạt động cùng lúc. Trong phiên hai peer hiện tại, một peer ViShare chỉ gửi một file tại một thời điểm.
- Lưu file nhận vào `Download/ViShare`; hỗ trợ giao diện tiếng Việt/Anh và sáng/tối.
- Foreground service cùng khóa Wi-Fi/CPU hỗ trợ truyền khi màn hình tắt; khả năng duy trì thực tế phụ thuộc Android và nhà sản xuất.
- Hỗ trợ Android 8.0 trở lên (API 26), thiết bị ARM có Wi-Fi Direct. APK hiện đóng gói native cho `arm64-v8a` và `armeabi-v7a`, không có thư viện Rust cho x86/x86_64.

## Bảo mật và giới hạn

ViShare mã hóa kết nối bằng QUIC/TLS và ghim vân tay chứng chỉ từ QR. Tuy nhiên, **app hiện tự xác nhận mã SAS và tự chấp nhận file đến**; việc hiển thị SAS không có nghĩa người dùng bắt buộc đối chiếu mã. Chỉ ghép nối với thiết bị và mã QR đáng tin cậy.

Đây chưa phải bản phát hành bảo mật hoàn thiện: broadcast receiver phục vụ smoke test và điều khiển qua adb chỉ được export trong bản debug (bản release đặt `exported=false`), nhưng các đường thử nghiệm vẫn có trong app. APK các bản phát hành hiện tại được ký bằng debug key, không phải khóa phát hành sản xuất. Tốc độ và khả năng hoạt động trên các thiết bị/OEM khác nhau chưa được kiểm chứng đầy đủ.

Giao thức hiện dùng ALPN `vishare/2`, không kết nối được với bản cũ dùng `vishare/1`; cần cập nhật cả hai thiết bị.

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

Workflow `.github/workflows/android-release.yml` cấu hình chạy khi push lên nhánh `main` hoặc chạy thủ công qua **Actions**. Nhánh mặc định hiện là `master`, nên push lên `master` không tự kích hoạt workflow này. Sau khi build, ký và kiểm tra chữ ký, workflow tải APK lên artifact `ViShare-release-apk` trong lần chạy đó; workflow không tạo GitHub Release.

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
