# Kiến trúc tổng thể — ViShare

> Trạng thái đối chiếu mã working tree: core, UniFFI và ứng dụng Android đã triển khai; kiểm thử thiết bị và hardening còn thiếu. Các mục `[Recommendation]` bên dưới là thiết kế/mục tiêu, không mặc nhiên đã triển khai. Xem tiến độ và bằng chứng tại `todos/phase-4-android-integration.md`.
> Ngày: 2026-11-21. Quy ước: **[Fact]** kiểm chứng · **[Assumption]** suy luận · **[Recommendation]** đề xuất.
> Tài liệu liên quan: `pairing-protocol.md` · `security.md` · `android-networking.md` · `dependencies.md` · `implementation-plan.md`.

---

## 1. Tổng quan

ViShare chia sẻ file P2P giữa hai Android qua QUIC/TLS 1.3 trên Wi-Fi Direct. Không server, không tài khoản, không identity lâu dài.

**Phân chia trách nhiệm (nguyên tắc gốc):**

| Tầng | Chịu trách nhiệm | Không làm |
|---|---|---|
| Kotlin (Android) | Wi-Fi Direct discovery/group, lấy `Network` + interface, permissions, Foreground Service, UI, mở file (SAF/MediaStore), QR hiển thị/quét | Không biết crypto, không parse protocol |
| Rust (core) | Ephemeral identity, pairing state machine, QUIC endpoint (Quinn), TLS config (Rustls), transfer protocol, BLAKE3 | Không quản lý Wi-Fi, không quyết định đường dẫn file |

**[Recommendation]** Mọi quyết định bảo mật (fingerprint, SAS, timeout pairing) nằm trong Rust — Kotlin chỉ hiển thị và báo sự kiện người dùng. Một nguồn sự thật duy nhất.

---

## 2. Thành phần và trách nhiệm

```mermaid
flowchart TB
    subgraph Android["Android (Kotlin + Compose)"]
        UI["UI: pairing screen, progress,<br/>quét/hiển thị QR"]
        NET["NetworkManager: WifiP2pManager,<br/>ConnectivityManager, Network.bindSocket"]
        FGS["Foreground Service<br/>(transfer dài)"]
        FS["File I/O: SAF/MediaStore,<br/>mở file, trả về FD"]
    end

    subgraph FFI["UniFFI boundary (control plane)"]
        API["Session API: async fn → suspend<br/>SessionListener (foreign trait)<br/>FD truyền dạng i32"]
    end

    subgraph Rust["Rust core (vishare-core)"]
        ID["identity: sinh key P-256 +<br/>cert self-signed (rcgen), fingerprint"]
        PAIR["pairing: state machine, QR payload,<br/>SAS từ exporter, timeout"]
        TRANS["transport: quinn Endpoint,<br/>TLS config + custom verifier,<br/>control/data streams"]
        XFER["transfer: protocol enum (postcard),<br/>stream file → FD, BLAKE3"]
        PROTO["protocol: message enum + framing"]
    end

    subgraph Stack["Network stack"]
        QUIC["Quinn 0.11 (QUIC)"]
        TLS["Rustls 0.23 (TLS 1.3, ring)"]
        TOK["Tokio runtime"]
    end

    UI --> API
    NET --> API
    FS --> API
    FGS -.-> UI
    API --> PAIR
    API --> TRANS
    API --> XFER
    PAIR --> ID
    PAIR --> TRANS
    TRANS --> PROTO
    XFER --> PROTO
    TRANS --> QUIC
    QUIC --> TLS
    TRANS --> TOK
    XFER --> TOK
```

### 2.1 Module split — quyết định crate

Đề bài liệt kê 6 crate (`vishare-core`, `vishare-identity`, `vishare-pairing`, `vishare-transport`, `vishare-transfer`, `vishare-ffi`). **[Recommendation] Không tách — gộp thành 2 crate:**

| Crate | Nội dung | Lý do tồn tại |
|---|---|---|
| `vishare-core` (rlib) | module `identity`, `pairing`, `transport`, `transfer`, `protocol` | Một thư viện logic, test được trên desktop không cần Android/JNA |
| `vishare-ffi` (cdylib) | UniFFI scaffolding, `#[uniffi::export]`, listener bridge | Ranh giới build artifact: `.so` cho Android; giữ core sạch dependency uniffi |

Lý do **không** tách 5 crate còn lại:

1. Không có consumer độc lập nào — mọi module chỉ phục vụ đúng một app.
2. Không có lý do versioning/release riêng.
3. Tách crate làm chậm build, tăng boilerplate (visibility, re-export) và làm refactor khó hơn — chi phí thật, lợi ích chỉ là "trông kiến trúc đẹp".
4. **[Recommendation]** Nếu sau này cần (vd: `identity` dùng lại cho mục đích khác), tách **khi đó** — chi phí tách sau thấp hơn nhiều so với duy trì 6 crate rỗng nghĩa từ đầu.

Workspace hiện tại đã được gộp về đúng 2 crate `vishare-core` và `vishare-ffi` theo quyết định này (xem `implementation-plan.md` Phase 0).

---

## 3. Data Flow

### 3.1 Luồng một phiên (tổng hợp)

```text
[Kotlin] createGroup + lấy Network/FD socket
     │  (xem android-networking.md)
[Rust]  sinh identity → QUIC endpoint → QR payload
[Kotlin] hiển thị QR ──(quang học)──► [Kotlin B] quét
[Rust B] connect → verify fingerprint → HELLO(sid,nonce) → SAS
[Rust]  hai phía tự PAIR_CONFIRM → Paired; SAS hiện để người dùng tự đối chiếu
[Kotlin B] chọn file → mở FD nguồn → [Rust B] TRANSFER_REQUEST{metadata}
[Kotlin A] tự mở FD đích và Accept → [Rust A] TRANSFER_ACCEPT
[Rust A] FILE_METADATA + data stream (raw bytes → QUIC uni stream)
[Rust B] stream → ghi thẳng vào FD đích, hash BLAKE3 trong lúc đọc
[Rust B] verify digest → FILE_COMPLETE{blake3}
[Kết thúc] đóng connection, drop identity, giải phóng network
```

**[Recommendation] Data plane không qua FFI:** file byte đi từ FD nguồn → QUIC → FD đích hoàn toàn trong Rust/Kotlin OS, **không copy qua JNI/JNA**. FFI chỉ mang control (lệnh, metadata, progress event). Chi tiết rationale: `dependencies.md` §5.

### 3.2 Stream layout trên một QUIC connection

**[Fact]** Quinn 0.11: `Connection::open_bi/accept_bi/open_uni/accept_uni`; các stream độc lập nhau (không head-of-line blocking giữa stream — lý do chọn QUIC thay TCP).

| Stream | Loại | Nội dung |
|---|---|---|
| Control stream (1 cái) | bidirectional, client B mở | Message protocol (§4), postcard + length-prefix |
| Data stream (1/file) | unidirectional, **người gửi** mở | `[u64 LE file_id][raw bytes]` — đúng `size` byte đã khai báo, đóng stream = hết file |

- **[Recommendation]** Control stream mở ngay sau handshake (viết byte đầu tiên từ phía open — **[Fact]** `accept_bi` chỉ hoàn tất khi peer đã ghi).
- `file_id` 8 byte đầu data stream để nhiều file song song không lẫn stream (QUIC uni stream không mang id).
- Truyền nhiều file đồng thời: mỗi file một data stream song song — QUIC tự multiplex.
- **[Recommendation]** Flow control: dựa vào QUIC stream/window control mặc định; không tự chế credit scheme.

### 3.3 Vòng đời secret

```text
rcgen sinh key (RAM) ─► rustls config ─► TLS handshake ─► exporter cho SAS
                                                          │
hết session / cancel / error ─► drop config + key + cache SAS ─► đóng endpoint
```

Chi tiết: `pairing-protocol.md` §2.5, `security.md` T8.

---

## 4. Transfer Protocol (tối thiểu)

**[Recommendation]** Một `enum` + Serde/Postcard cho control plane; file bytes gửi **raw**. Không message format phức tạp, không protobuf, không schema ngoài.

### 4.1 Framing

```text
[u32 LE length][postcard payload]      // control stream, max 64 KiB/message
```

Decode lỗi / vượt max → đóng connection (peer không tương thích).

### 4.2 Messages

```rust
// Ghi chú minh họa thiết kế — không phải code production.
enum Msg {
    // --- Pairing (xem pairing-protocol.md) ---
    Hello      { sid: [u8; 16], nonce: [u8; 16], device_name: String },
    HelloAck   { device_name: String },
    PairConfirm,

    // --- Transfer ---
    TransferRequest { file_id: u64, filename: String, size: u64 },
    TransferAccept  { file_id: u64 },
    TransferReject  { file_id: u64, reason: RejectReason },
    TransferCancel  { file_id: u64 },
    FileMetadata    { file_id: u64, filename: String, size: u64 },
    FileComplete    { file_id: u64, blake3: [u8; 32] },
    ResumeRequest   { file_id: u64, offset: u64 },
    ResumeAck       { file_id: u64, offset: u64 },
}

enum RejectReason { Declined, Busy, InsufficientSpace, Unsupported }
```

| Message | Vai trò | Ghi chú |
|---|---|---|
| `HELLO` / `HELLO_ACK` / `PAIR_CONFIRM` | Pairing | `sid`+`nonce` bắt buộc — sai → đóng connection |
| `TRANSFER_REQUEST` | Người gửi xin gửi 1 file | Chứa tên và kích thước; UI hiện tự Accept, không hiện dialog |
| `TRANSFER_ACCEPT` / `TRANSFER_REJECT` | B quyết định | Core hỗ trợ quyết định Accept/Reject; UI hiện tự Accept |
| `TRANSFER_CANCEL` | Hủy giữa chừng | Đóng data stream tương ứng |
| `FILE_METADATA` | Khai báo trước data stream | Chứa ID, tên và kích thước; digest chỉ có trong `FILE_COMPLETE` |
| `FILE_DATA` | **Không phải message** — raw bytes trên data stream (sau 8 byte `file_id`) | Đúng `size` byte rồi đóng stream |
| `FILE_COMPLETE` | Người gửi báo xong + digest | Người nhận verify BLAKE3 của mình → khớp mới ghi nhận hoàn tất |
| `RESUME_REQUEST` / `RESUME_ACK` | Tiếp tục từ `offset` | Chỉ có variant protocol; engine và UI chưa triển khai resume theo offset |

**[Fact]** `postcard` 1.1.3 + `serde` derive là đủ; kích thước message nhỏ. **[Recommendation]** `filename` = basename UTF-8, không path (chống T9 — `security.md`).

### 4.3 Timeout & disconnect

| Thông số | Giá trị đề xuất | Nguồn |
|---|---|---|
| `max_idle_timeout` | 30s (mặc định Quinn; hiệu lực = min hai phía — **[Fact]**) | Giữa các file, bật `keep_alive_interval` ~10s khi transferring |
| Connect timeout | 15s | B thử kết nối, fail → UI "không tìm thấy" |
| Pairing timeouts | QR 120s · SAS 120s | `pairing-protocol.md` §7 |
| Disconnect | QUIC idle timeout / `Connection::closed()` | Đóng session, dừng transfer; resume chưa triển khai, UI dọn file dở khi hủy |

**[Recommendation]** Kết thúc graceful: gửi `FILE_COMPLETE` cuối, `Connection::close(0, b"bye")`, `Endpoint::wait_idle()` ngắn để flush.

---

## 5. Tích hợp Quinn — đường ít phức tạp nhất

1. Luồng `Session` hiện tại: Kotlin tạo socket host bind IP P2P và port, thử `Network.bindSocket()` nếu tìm thấy Network, chuyển FD dup sang Rust và đóng socket Java gốc; client tạo endpoint trong Rust với socket auto-bind. Luồng smoke cũng có client socket Kotlin (`android-networking.md` §4).
2. Rust: `UdpSocket::from_raw_fd(fd)` (hoặc `socket2`) → `quinn::Endpoint::new(EndpointConfig, Some(server_config) | None, socket, runtime)`.
   **[Fact]** `Endpoint::new` nhận socket + `Arc<dyn Runtime>` — BYO socket là API chính thức, không fork Quinn.
3. Server: `endpoint.accept()` → `Incoming` → `Connection`. Client: `endpoint.set_default_client_config(...)`, `connect(addr, server_name)`.
4. TLS config với custom verifier + ALPN `b"vishare/2"`, tắt resumption (`pairing-protocol.md` §3); bản cũ dùng `vishare/1` không kết nối được.
5. Một Tokio multi-thread runtime toàn cục trong `vishare-core`, UniFFI bridge qua `runtime.spawn` (`dependencies.md` §5).

Chi tiết bind socket vào Wi-Fi Direct network: `android-networking.md`.

---

## 6. Trạng thái phiên (không dùng DB)

**[Recommendation]** Một `Session` struct trong `Mutex`/`RwLock` (đối tượng UniFFI `Arc<Session>`):

```text
Session {
    state: PairingState,          // state machine (pairing-protocol.md §8)
    sid, nonce, identity: Option<EphemeralIdentity>,
    connection: Option<quinn::Connection>,
    sas: Option<String>,
    transfers: HashMap<u64, TransferState>,
}
```

- **[Recommendation]** MVP: **một** session hoạt động tại một thời điểm mỗi app instance — không cần scheduler/DB.
- Hết session = drop struct. Không persistent state ở bất kỳ đâu (không account, không trusted device).

---

## 7. Lý do các lựa chọn chính (trade-off tóm tắt)

| Quyết định | Vấn đề | Chọn | Phương án đơn giản hơn? |
|---|---|---|---|
| QUIC (Quinn) thay TCP | Multiplex file, mất gói không chặn nhau | QUIC/TLS 1.3 | TCP+TLS được nhưng tự lo multiplex; QUIC đã là yêu cầu đề bài |
| TLS exporter cho SAS | Cần shared secret đã xác thực | `export_keying_material` | Không có phương án nào đơn giản hơn — đây là API chính xác cho việc này |
| Fingerprint trong QR + SAS | Xác thực peer không server | Cả hai (máy + người) | Chỉ SAS: chống MITM được nhưng phụ thuộc 100% người dùng; chỉ QR: không xác nhận 2 chiều. Kết hợp = 2 lớp, chi phí 0 |
| Server-auth only (không mTLS) | A xác thực B bằng gì? | SAS + user confirm | mTLS thêm cert nhưng không thêm bảo mật thực (cert ephemeral không có giá trị identity) — `pairing-protocol.md` §3.2 |
| Postcard enum cho control | Message format | Enum + length-prefix | Tự viết varint cũng được nhưng serde đã có; postcard nhỏ, no_std |
| 2 crate thay 6 | Kiến trúc module | core + ffi | Tách nhiều hơn = chi phí duy trì thật, lợi ích không |
| FD qua FFI, data plane ngoài | Truyền file lớn | FD `i32` | Copy qua FFI đơn giản hơn nhưng chậm/ốn RAM với file GB |

---

## 8. Ranh giới với các tài liệu khác

- Luồng pairing chi tiết, QR, SAS, state machine → `pairing-protocol.md`
- Threat model, giới hạn bảo mật → `security.md`
- Wi-Fi Direct, Network binding, permissions, Foreground Service → `android-networking.md`
- Phiên bản dependency, UniFFI vs JNI → `dependencies.md`
- Trình tự triển khai, PoC, acceptance criteria → `implementation-plan.md`
