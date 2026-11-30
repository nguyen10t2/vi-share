# Dependency Audit — ViShare

> Trạng thái: bảng nghiên cứu và quyết định dependency ban đầu; core, FFI và Android đã được triển khai. Phiên bản thực tế lấy từ `Cargo.lock`, các `Cargo.toml` và cấu hình Gradle; kết quả build lịch sử xem `todos/`.
> Ngày kiểm tra: 2026-11-21. Phiên bản lấy trực tiếp từ crates.io API, API lấy từ docs.rs và tài liệu chính thức.
> Quy ước: **[Fact]** = đã kiểm chứng từ nguồn chính thức · **[Assumption]** = suy luận hợp lý, chưa kiểm chứng thực địa · **[Recommendation]** = đề xuất thiết kế.

---

## 1. Nguyên tắc chọn dependency

1. Chỉ thêm dependency khi nó giải quyết một vấn đề cụ thể không thể làm tốt bằng std hoặc dependency đã có.
2. Ưu tiên dependency pure-Rust (build chéo Android đơn giản, không cần toolchain C).
3. Mỗi dependency phải có vai trò rõ ràng trong MVP; cái gì chưa cần thì không đưa vào.

---

## 2. Dependency matrix (MVP)

Tất cả phiên bản là **max stable trên crates.io tại thời điểm kiểm tra** (2026-11-21).

| Crate | Phiên bản | Vai trò | Android target | MSRV | Kết luận |
|---|---|---|---|---|---|
| `quinn` | 0.11.12 | QUIC transport: `Endpoint`, `Connection`, bidirectional streams | pure Rust | 1.85 | **Cần (MVP)** |
| `quinn-proto` | 0.11.19 | State machine QUIC (transitive qua `quinn`) | pure Rust | 1.85 | Không cần khai báo trực tiếp |
| `rustls` | 0.23.46 | TLS 1.3 cho QUIC (qua feature `rustls` của quinn) | pure Rust + crypto provider | 1.71 | **Cần (MVP)** |
| `rcgen` | 0.14.10 | Sinh key ECDSA P-256 + certificate self-signed ephemeral | pure Rust | 1.88 ⚠ cao nhất | **Cần (MVP)** |
| `tokio` | 1.54.1 | Async runtime (Quinn yêu cầu tokio reactor) | pure Rust | 1.85 | **Cần (MVP)** |
| `blake3` | 1.8.7 | Toàn vẹn file (`hash`, `Hasher`) | pure Rust, SIMD NEON trên aarch64 (tự động) | ≥ 1.85 (edition 2024) | **Cần (MVP)** |
| `serde` | 1.0.229 | Derive cho protocol enum | pure Rust | 1.56 | **Cần (MVP)**, feature `derive` |
| `postcard` | 1.1.3 | Wire format cho message protocol (no_std serde) | pure Rust | — | **Cần (MVP)** |
| `uniffi` | 0.32.2 | Rust↔Kotlin binding (proc-macro + bindgen) | pure Rust | — | **Cần (MVP)**, features `cli` + `build` |
| `thiserror` | 2.0.21 | `Error` derive → `uniffi::Error` | pure Rust | 1.77 | **Cần (MVP)** |
| `cargo-ndk` | 4.1.2 | Cross-compile 4 target Android | công cụ build (host) | — | **Cần (build tooling)** |
| `sha2` | 0.11.1 | SHA-256 fingerprint | pure Rust | 1.88 | **Không cần** — xem §4 |
| `bytes` | 1.12.2 | Buffer (`Bytes`) | pure Rust | 1.57 | **Tùy chọn** — chỉ thêm khi buffer chunk trong transfer |
| `anyhow` | 1.0.104 | Lỗi tầng ứng dụng | pure Rust | 1.68 | **Không cần** trong thư viện FFI |
| `jni` | 0.22.4 | Raw JNI | cần NDK/JVM | 1.85 | **Không cần** — xem §5 |

**Kotlin side:** `net.java.dev.jna:jna:5.12.0@aar` (bắt buộc — binding UniFFI Kotlin gọi native qua JNA, không phải JNI) và `kotlinx-coroutines-core ≥ 1.6`. *(Nguồn: [UniFFI Kotlin/Gradle docs](https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html))* — **đã thêm** vào `app/app/build.gradle.kts` (coroutines qua version catalog).

---

## 3. Ghi chú từng dependency

### quinn 0.11.12
- **API quan trọng:** `Endpoint::client/server` + `Endpoint::new` (nhận socket tự tạo — xem `docs/android-networking.md`), `Connection::{open_bi, accept_bi, close, export_keying_material, peer_identity}`, `TransportConfig::{max_idle_timeout, keep_alive_interval, send_window, receive_window}`.
- **[Fact]** Quinn 0.11 phụ thuộc `rustls ^0.23.5`, `tokio ^1.28.1`, `quinn-proto ^0.11.18`. Feature mặc định: `runtime-tokio`, `rustls-ring`.
- **[Fact]** `quinn::Connection::export_keying_material(output, label, context)` cho phép hai peer sinh cùng chuỗi byte từ TLS session — nền tảng cho SAS (xem `docs/pairing-protocol.md`).
- **[Assumption]** Quinn 0.12 đang phát triển trên main (đã version 0.12.0-dev). Không cần chờ; 0.11 là stable.

### rustls 0.23.46
- **Crypto provider [Fact]:** rustls 0.23 mặc định `aws-lc-rs`; `ring` chọn được qua feature `ring`.
- **[Recommendation]** Dùng **`ring`** (đúng default của quinn 0.11 `rustls-ring`, cũng là default của rcgen 0.14). Lý do: `aws-lc-sys` build C/ASM, cần CMake + C toolchain trỏ vào NDK; `ring` build với `cc` + NDK clang là đủ. Trên Android, hiệu năng chênh lệch không đáng kể cho use case chia sẻ file.
- **[Fact — Phase 0 thực địa]** Manifest hiện tại: `rustls = { default-features = false, features = ["ring"] }` — tắt default feature để **loại `aws-lc-rs`** khỏi dependency tree. Nếu để default, cả 2 provider cùng compile → `rustls::...builder()` panic "multiple providers" trừ khi gọi `install_default()`. `transport::config::install_crypto_provider()` vẫn install `ring` tường minh.
- 0.24 chỉ có bản `dev` — không dùng.

### rcgen 0.14.10
- **API quan trọng:** `KeyPair::generate(&PKCS_ECDSA_P256_SHA256)`, `CertificateParams::new()`, `params.self_signed(&key_pair)`, `Certificate::serialize_der()`, `KeyPair::serialize_der()`. Chi tiết cấu hình certificate: xem `docs/pairing-protocol.md`.
- **[Fact]** Default backend là `ring`. MSRV 1.88 — quyết định MSRV toàn workspace.

### tokio 1.54.1
- **Features tối thiểu [Recommendation]:** `rt-multi-thread` (worker thread drive reactor trong khi Kotlin poll), `net`, `time` (đúng bộ quinn `runtime-tokio` enable), `sync` (mpsc/oneshot cho event/cancel), `macros` (cho `#[tokio::test]`).
- `fs`/`io-util` **không cần** nếu Kotlin mở file và bàn giao FD cho Rust (xem §5).

### blake3 1.8.7
- **[Fact]** Pure Rust, SIMD NEON trên aarch64 tự động bật (feature `neon`/`no_neon`), không có dependency build C.
- Dùng cho: hash file khi transfer (FILE_COMPLETE mang digest BLAKE3-256); resume còn là đề xuất, chưa có engine.

### serde + postcard
- **Vai trò:** serialize protocol enum (`HELLO`, `TRANSFER_REQUEST`, …) trên control stream. Một enum + Serde/Postcard là đủ — không thiết kế message format phức tạp.
- **[Fact]** postcard 1.1.3 maintained (repo cập nhật 2026-11), release chậm nhưng ổn định. Phương án thay thế khả dĩ: `bincode` 2.x hoặc tự viết varint — cả hai đều ổn nhưng không có lý do thay postcard khi serde đã là dependency.
- **[Recommendation]** Dùng postcard cho **control plane**. Data plane (`FILE_DATA`) gửi **raw byte** trên stream, không qua serde.

### uniffi 0.32.2
- **[Fact]** `uniffi_cli` **không tồn tại** trên crates.io — CLI đến từ crate `uniffi` với feature `cli`. `uniffi_bindgen` 0.32.2 là transitive, không khai báo trực tiếp. Workspace Cargo là manifest ảo nên `cargo run --features=uniffi/cli --bin uniffi-bindgen` từ root **không** tìm thấy bin; cách chạy đã xác nhận: bin `uniffi-bindgen` (`uniffi::uniffi_bindgen_main()`) khai báo trong `vishare-ffi` + `cargo run -p vishare-ffi --features uniffi/cli --bin uniffi-bindgen -- generate --library ...`.
- **[Fact]** Proc-macro mode (`#[uniffi::export]` + `uniffi::setup_scaffolding!()`) là khuyến nghị hiện tại; chế độ "chỉ UDL" chính thức deprecated. Proc-macro **bắt buộc** library mode (`generate --library`).
- **[Fact]** Binding metadata nhúng trong `.so` là platform-agnostic — sinh Kotlin binding từ desktop build cũng được.
- **[Assumption]** UniFFI không khai báo MSRV; proc-macro được docs mô tả là "relatively new… things may change". Rủi ro chấp nhận được: API ổn định quanh 0.28–0.32.

### thiserror 2.0.21
- Kết hợp `#[derive(thiserror::Error, uniffi::Error)]`; dùng `#[uniffi(flat_error)]` cho lỗi mang nội dung opaque (io/quinn), field đầy đủ cho lỗi domain.

---

## 4. Quyết định loại bỏ: `sha2`

- **[Fact]** BLAKE3 đã là dependency bắt buộc (toàn vẹn file). Certificate fingerprint theo đề bài là SHA-256 trên DER — fingerprint chỉ được so sánh, không tham gia protocol crypto.
- **[Fact]** Rust phải tính SHA-256 trong custom verifier (hash cert DER nhận được để so với fingerprint từ QR). **[Recommendation]** Dùng `ring::digest` (`ring` đã nằm sẵn trong dependency tree qua rustls-ring — thêm làm direct dependency không tăng transitive) thay vì thêm `sha2`. Phía Kotlin hiển thị fingerprint: `MessageDigest("SHA-256")` có sẵn.
- **[Recommendation]** Không thêm `sha2` ở MVP. **[Fact]** rustls không re-export `sha2`.

---

## 5. UniFFI vs JNI — quyết định kiến trúc FFI

| Tiêu chí | UniFFI 0.32 | Raw JNI (`jni` 0.22) |
|---|---|---|
| API async | `#[uniffi::export] async fn` → Kotlin `suspend fun`; Kotlin drive future qua `rust_future_poll/complete/free` | tự viết toàn bộ |
| Runtime | **UniFFI không tự sở hữu async runtime** — bridge sang Tokio bằng `runtime.spawn` + await `JoinHandle` (pattern chính thức trong docs) | tự quản lý |
| Callback/event | Foreign trait `#[uniffi::export(with_foreign)]` (`Arc<dyn Trait>`, method phải trả `Result`) — "callback interface" cũ soft-deprecated | `GlobalRef` + `attach_current_thread`, viết tay |
| Error handling | `#[derive(uniffi::Error)]` → Kotlin throw | `throw_new` thủ công |
| Memory ownership | Object = `Arc<T>`, không `&mut self`; `Vec<u8>` copy qua lại; `&[u8]` zero-copy Kotlin→Rust (direct ByteBuffer) | marshal thủ công, copy |
| Truyền FD | FD = `i32` thuần — `ParcelFileDescriptor.detachFd()` → pass → `FromRawFd` | cũng làm được nhưng viết tay |
| Build Android | `cargo-ndk` + `uniffi-bindgen generate --library`; JNA ≥ 5.12.0 `@aar` | thủ công, không schema |
| Duy trì lâu dài | Schema + codegen, ít glue drift | mọi method đăng ký/mangle thủ công |

**[Recommendation] Chọn UniFFI** cho control plane. Raw JNI không có lý do kỹ thuật nào trong project này:
- Truyền file descriptor **không** phải lý do dùng JNI — FD là số nguyên, UniFFI truyền bình thường.
- Overhead per-call của JNA chỉ đáng ngại ở data plane — mà data plane **không đi qua FFI** (xem dưới).

**Triển khai hiện tại:** một đối tượng UniFFI `Session` với hàm blocking chạy trên executor và `snapshot()` được Kotlin poll; chưa có `SessionListener`/callback. Các gạch đầu dòng sau là **mẫu kiến trúc đề xuất ban đầu**, không mô tả API hiện có.

**Mẫu kiến trúc [Recommendation]:**
- **Control plane qua UniFFI:** object `PairingSession`/`TransferSession` (`Arc<T>`), các `async fn` bridge sang global `tokio::runtime::Runtime`, sự kiện (progress, SAS ready, transfer complete) đẩy qua foreign trait `SessionListener`.
- **Data plane ngoài FFI:** Kotlin mở/điều khiển file đích, bàn giao FD (`detachFd()` → `i32`) cho Rust; Rust stream QUIC → FD trực tiếp, không copy qua FFI. Progress báo qua listener. BLAKE3 verify trong Rust.
- Thread: khi Tokio worker gọi ngược vào Kotlin, attach trước (`attach_current_thread_permanently` trong `on_thread_start`) — JNA re-attach mỗi lần call là thao tác nặng *(nguồn: [UniFFI Kotlin docs](https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html))*.

---

## 6. MSRV và Rust edition

- **[Fact]** Sàn MSRV của toàn bộ dependency: **1.88** (rcgen 0.14.10; `sha2` 0.11 nếu thêm cũng 1.88). quinn 0.11: 1.85 · rustls 0.23: 1.71 · tokio 1.54: 1.85 · blake3 1.8.7: edition 2024 ⇒ ≥ 1.85.
- **[Recommendation]** Khai báo `rust-version = "1.88"` trong workspace manifest. Stable toolchain hiện tại thỏa mãn.
- **[Fact]** Toàn bộ dependency chính là pure Rust. Build Android với `cargo-ndk` + `ring` không cần gì ngoài NDK toolchain.

---

## 7. Dependency KHÔNG đưa vào MVP

| Thành phần | Lý do bỏ |
|---|---|
| PKI / CA library | Không xây PKI riêng — self-signed ephemeral + fingerprint pin |
| Database (sqlite, sled, …) | Pairing session sống trong RAM, hết hạn/hủy là xong |
| `sha2`, `hex`, `base64` | Fingerprint hiển thị: Kotlin `MessageDigest` + formatter có sẵn; QR payload encode bằng encoder hệ thống. Chỉ thêm khi code thực tế cần |
| `anyhow` | Lỗi qua `thiserror` + `uniffi::Error` là đủ |
| `bytes` | Thêm khi (và chỉ khi) transfer cần buffer chunk |
| Raw `jni` | UniFFI đáp ứng toàn bộ yêu cầu (§5) |
| `aws-lc-rs` khai báo trực tiếp | Không dùng provider này; `ring` thực tế là dependency trực tiếp để tính fingerprint SHA-256 |
| Crate tách rời (`vishare-identity`, `vishare-pairing`, …) | Xem `docs/architecture.md` §module — gộp trừ khi có lý do độc lập |

---

## 8. Rủi ro cần theo dõi

1. **[Assumption]** `uniffi` không có MSRV declared và proc-macro "things may change" — ghim phiên bản chính xác (`=0.32.x` hoặc `~0.32`) trong workspace.
2. **[Fact]** `uniffi-bindgen-kotlin-jni` (experimental, chưa lên crates.io) có thể sinh binding thuần JNI, bỏ JNA — theo dõi, không phụ thuộc.
3. **[Assumption]** Quinn 0.12 sắp tới — nâng cấp là việc của phase sau MVP, không block.
4. **[Recommendation]** Sau khi chốt danh sách trên, chạy `cargo deny`/`cargo audit` định kỳ — nhưng đây là tooling, không phải dependency runtime.

---

## Nguồn tham khảo

- crates.io API (phiên bản, dependencies, MSRV từ manifest) — truy vấn 2026-11-21
- [docs.rs/quinn 0.11.12](https://docs.rs/quinn/0.11.12/quinn/) — API `Connection`, exporter
- [UniFFI docs (latest = 0.32.x)](https://mozilla.github.io/uniffi-rs/latest/) — proc-macro, async, foreign traits, Kotlin/Gradle, bytes
- [rustls README](https://github.com/rustls/rustls) — crypto provider (aws-lc-rs vs ring)
- [jni-rs docs](https://docs.rs/jni/) — so sánh raw JNI
